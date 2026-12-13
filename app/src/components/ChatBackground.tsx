// A seção Em segundo plano do painel de detalhes do chat (ADR 0032): o que o Claude Code deixou rodando e que segura
// o turno, com o botão de parar. Só aparece com a lista cheia.
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { SquareIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { runningBackground } from "@/lib/background";
import { useTaskEvents } from "@/lib/daemon";
import { elapsed } from "@/lib/format";
import { defineControl } from "@/lib/control-actions";

const backgroundStopAction = defineControl("chatBackground.backgroundStop", "chat.backgroundStop");


const HEADING = "text-muted-fg text-xs font-semibold tracking-wide uppercase";
const KINDS = new Set(["local_bash", "local_agent"]);

export function ChatBackground({ task }: { task: Task }) {
  const { t } = useTranslation();
  const events = useTaskEvents(task.id).data;
  const items = runningBackground(task, events);
  const now = useNow(items.length > 0 ? 1000 : 60_000);
  const stop = useMutation({ mutationFn: (taskId: string) => api.stopBackground(task.id, taskId) });
  if (items.length === 0) return null;

  return (
    <section aria-label={t("chat.background")} className="flex flex-col gap-2">
      <h3 className={HEADING}>{t("chat.background")}</h3>
      <ul aria-label={t("chat.backgroundList")} className="flex flex-col gap-1">
        {items.map((item) => {
          const name = item.description ?? item.task_id;
          const kind = item.kind && KINDS.has(item.kind) ? t(`chat.backgroundKind.${item.kind}`) : item.kind;
          const stopping = stop.isPending && stop.variables === item.task_id;
          return (
            <li key={item.task_id} className="flex min-w-0 items-center gap-2 text-sm">
              <div className="flex min-w-0 flex-1 flex-col">
                <span className="truncate" title={name}>{name}</span>
                <span className="text-muted-fg truncate text-xs tabular-nums">
                  {[kind, t("chat.backgroundSince", { duration: elapsed(now - Date.parse(item.since)) })].filter(Boolean).join(" · ")}
                </span>
              </div>
              <Button
                aria-label={t("chat.backgroundStop", { name })}
                title={t("services.stop")}
                {...backgroundStopAction.button(() => stop.mutate(item.task_id), { disabled: stopping })}
                className="text-failed size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none"
              >
                <SquareIcon aria-hidden className="size-4" />
              </Button>
            </li>
          );
        })}
      </ul>
      {stop.isError && <p role="alert" className="text-failed text-xs">{stop.error.message}</p>}
    </section>
  );
}
