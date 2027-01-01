// A seção Em segundo plano do painel de detalhes do chat (ADR 0032): os comandos que a CLI deixou rodando e que seguram o
// turno. Os subagentes têm a própria seção (`ConversationSubagents`). O nome abre o comando e a saída (ADR 0063), e Parar encerra só ele. Só aparece com a lista cheia.
import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { DetailGroup } from "./DetailGroup";
import { ChevronRightIcon, TerminalIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { isSubagent, runningBackground, type RunningBackground } from "@/lib/background";
import { useAgentFeature, useTaskEvents } from "@/lib/daemon";
import { elapsed } from "@/lib/format";
import { BackgroundCommandDialog } from "./BackgroundCommandDialog";

/** O nome de cada tipo que as CLIs mandam. */
const KINDS: Record<string, string> = { local_bash: "local_bash", run_command: "local_bash", local_workflow: "local_workflow" };

export function ChatBackground({ task }: { task: Task }) {
  const { t } = useTranslation();
  const has = useAgentFeature();
  const events = useTaskEvents(task.id).data;
  const items = runningBackground(task, events).filter((item) => !isSubagent(item));
  const now = useNow(items.length > 0 ? 1000 : 60_000);
  const stop = useMutation({ mutationFn: (taskId: string) => api.stopBackground(task.id, taskId) });
  const [open, setOpen] = useState<RunningBackground | null>(null);

  const detail = (item: RunningBackground) => {
    const kind = item.kind && (KINDS[item.kind] ? t(`chat.backgroundKind.${KINDS[item.kind]}`) : item.kind);
    return [kind, t("chat.backgroundSince", { duration: elapsed(now - Date.parse(item.since)) })].filter(Boolean).join(" · ");
  };

  return (
    <>
      {items.length > 0 && (
        <DetailGroup id="background" icon={TerminalIcon} label={t("chat.background")}>
          <ul aria-label={t("chat.backgroundList")} className="flex flex-col gap-1">
            {items.map((item) => {
              const name = item.description ?? item.task_id;
              const opens = has(task.agent, "background_output");
              const lines = (
                <>
                  <span className="w-full truncate" title={name}>{name}</span>
                  <span className="text-muted-fg w-full truncate text-xs tabular-nums">{detail(item)}</span>
                </>
              );
              return (
                <li key={item.task_id} className="flex min-w-0 items-center gap-2 text-sm">
                  {opens ? (
                    <Button
                      aria-label={t("chat.backgroundOpen", { name })}
                      onClick={() => setOpen(item)}
                      className="hover:bg-muted h-auto min-w-0 flex-1 items-center gap-1 border-transparent bg-transparent px-1 py-0.5 text-start font-normal shadow-none"
                    >
                      <span className="flex min-w-0 flex-1 flex-col">{lines}</span>
                      <ChevronRightIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                    </Button>
                  ) : (
                    <div className="flex min-w-0 flex-1 flex-col px-1 py-0.5">{lines}</div>
                  )}
                  {has(task.agent, "stop_background") && (
                    <Button
                      aria-label={t("chat.backgroundStop", { name })}
                      onClick={() => stop.mutate(item.task_id)}
                      disabled={stop.isPending && stop.variables === item.task_id}
                      className="text-failed h-7 shrink-0 px-2 text-xs"
                    >
                      {t("services.stop")}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
          {stop.isError && <p role="alert" className="text-failed text-xs">{stop.error.message}</p>}
        </DetailGroup>
      )}
      {open && (
        <BackgroundCommandDialog
          key={open.task_id}
          taskId={task.id}
          item={open}
          running={items.some((item) => item.task_id === open.task_id)}
          detail={detail(open)}
          onClose={() => setOpen(null)}
        />
      )}
    </>
  );
}
