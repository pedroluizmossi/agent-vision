// Uma subtarefa ao lado da conversa que a delegou: a versão estreita da conversa (`ChatView`), com o campo para falar com ela.
import { createContext, lazy, Suspense, useContext } from "react";
import { useTranslation } from "react-i18next";
import { PanelRightOpenIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { subtaskWidth } from "@/lib/detail-layout";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { taskHeading, taskRequest } from "@/lib/task-name";
import { DetailsPanel } from "./ConversationDetails";
import { StatusBadge } from "./StatusBadge";

// O `ChatView` usa o `Transcript`, que usa o botão daqui.
const ChatView = lazy(() => import("./ChatView").then((module) => ({ default: module.ChatView })));

const Beside = createContext<((id: string) => void) | null>(null);
/** Como abrir uma subtarefa ao lado; sem ele (painéis estreitos, sessões), o botão não aparece. */
export const SubtaskScope = Beside.Provider;

export function OpenBeside({ id, name }: { id: string; name: string }) {
  const { t } = useTranslation();
  const open = useContext(Beside);
  if (!open) return null;
  const label = t("conversationNav.openBeside", { name });
  return (
    <Button aria-label={label} title={label} onClick={() => open(id)}
      className="text-muted-fg ms-auto size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none">
      <PanelRightOpenIcon aria-hidden className="size-3.5" />
    </Button>
  );
}

/** `label`: o nome do painel quando o que abre ao lado não é uma subtarefa (o Ao vivo abre qualquer conversa). */
export function SubtaskPanel({ task, label, onClose }: { task: Task; label?: string; onClose: () => void }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const title = taskHeading(task);
  return (
    <DetailsPanel
      label={label ?? t("conversationNav.subtask", { name: title })}
      closeLabel={t(label ? "comms.flow.close" : "conversationNav.closeSubtask")}
      onClose={onClose}
      resize={{ label: t("conversationNav.resizeSubtask"), value: settings.subtaskWidth, clamp: subtaskWidth, save: (next) => update({ subtaskWidth: next }) }}
      selector={
        <div className="flex min-w-0 items-center gap-2">
          <h2 className="min-w-0 flex-1 truncate text-sm font-medium" title={taskRequest(task)}>{title}</h2>
          <StatusBadge status={task.status} />
        </div>
      }
    >
      <Suspense fallback={null}>
        {/* Sem o escopo de fora: a subtarefa de uma subtarefa não troca o painel por baixo de quem lê. */}
        <SubtaskScope value={null}><ChatView key={task.id} task={task} compact /></SubtaskScope>
      </Suspense>
    </DetailsPanel>
  );
}
