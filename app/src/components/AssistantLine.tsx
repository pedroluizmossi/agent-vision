// O nível e o registro da conversa do assistente, na linha embaixo do campo, onde as outras conversas mostram a autonomia (ADR 0039).
import { useTranslation } from "react-i18next";
import { ChevronDownIcon } from "lucide-react";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { toast } from "@ui-sdk/react/toast";
import type { AssistantAction, AssistantLevel, Task } from "@/api";
import { ASSISTANT_LEVELS, conversationLevel, useAssistantActions, useAssistantSettings, useSetConversationLevel } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { LineSelect } from "./ComposerLine";

const STATE_TONE: Record<AssistantAction["state"], string> = {
  pending: "text-primary",
  done: "text-completed",
  failed: "text-failed",
  denied: "text-muted-fg",
  expired: "text-muted-fg",
};
const DEFAULT = "default";

export function AssistantLine({ task }: { task: Task }) {
  return (
    <>
      <ConversationLevel task={task} />
      <ConversationHistory task={task} />
    </>
  );
}

/** O nível só desta conversa: o padrão do daemon, perguntar ou total. */
function ConversationLevel({ task }: { task: Task }) {
  const { t } = useTranslation();
  const fallback = useAssistantSettings().data?.level;
  const save = useSetConversationLevel(task.id);
  return (
    <LineSelect
      label={t("assistant.level.label")}
      title={t("assistant.level.label")}
      value={conversationLevel(task) ?? DEFAULT}
      items={[
        { value: DEFAULT, label: fallback ? t("assistant.level.default", { level: t(`assistant.level.${fallback}`) }) : t("assistant.level.defaultUnknown") },
        ...ASSISTANT_LEVELS.map((level) => ({ value: level, label: t(`assistant.level.${level}`) })),
      ]}
      disabled={save.isPending}
      onChange={(value) => save.mutate(value === DEFAULT ? null : (value as AssistantLevel), {
        onError: (e) => void toast.error(t("assistant.level.error"), { description: e.message }),
      })}
    />
  );
}

/** O que já foi respondido ou feito, numa lista por cima da conversa. */
function ConversationHistory({ task }: { task: Task }) {
  const { t } = useTranslation();
  const settled = (useAssistantActions(task.id, true).data ?? []).filter((action) => action.state !== "pending").reverse();
  if (!settled.length) return null;
  return (
    <Popover>
      <PopoverTrigger title={t("assistant.actions.historyList")}
        className="text-muted-fg hover:text-fg focus-visible:text-fg inline-flex h-6 shrink-0 items-center gap-1 border-transparent bg-transparent px-0 text-xs font-normal shadow-none">
        <span>{t("assistant.actions.changes", { count: settled.length, formatted: count(settled.length) })}</span>
        <ChevronDownIcon aria-hidden className="size-3 shrink-0" />
      </PopoverTrigger>
      <PopoverContent align="start" className="w-[min(27rem,90vw)] max-w-none">
        <PopoverTitle className="text-sm font-semibold">{t("assistant.actions.title")}</PopoverTitle>
        <SettledActions actions={settled} className="-m-1 max-h-64 overflow-y-auto overscroll-y-contain p-1" popup />
      </PopoverContent>
    </Popover>
  );
}

/** Uma linha por mudança já respondida: o estado e o resumo. */
export function SettledActions({ actions, className, popup }: { actions: AssistantAction[]; className?: string; /** Aberta por cima: recebe o foco, para rolar pelo teclado, e mostra o resumo inteiro. */ popup?: boolean }) {
  const { t } = useTranslation();
  return (
    <ul aria-label={t("assistant.actions.historyList")} tabIndex={popup ? 0 : undefined} className={cx("flex flex-col gap-1 text-xs", className)}>
      {actions.map((action) => (
        <li key={action.id} className="flex min-w-0 shrink-0 items-baseline gap-2" title={[action.summary, action.result].filter(Boolean).join("\n")}>
          <span className={cx("shrink-0 font-medium", STATE_TONE[action.state])}>
            {t(action.state === "done" && action.decided_by === "level" ? "assistant.state.auto" : `assistant.state.${action.state}`)}
          </span>
          <span className={cx("min-w-0", popup ? "break-words" : "truncate")}>{action.summary}</span>
        </li>
      ))}
    </ul>
  );
}
