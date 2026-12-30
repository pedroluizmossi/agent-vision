import { useTranslation } from "react-i18next";
import { BrainIcon, MessageSquareIcon, WrenchIcon } from "lucide-react";
import type { Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { currentActivity } from "@/lib/board";
import { cx } from "@/lib/cx";
import { useTaskActivity } from "@/lib/daemon";
import { elapsed } from "@/lib/format";

const ACTIVITY_ICON = { tool: WrenchIcon, thinking: BrainIcon, message: MessageSquareIcon } as const;

/** O que a tarefa faz agora e há quanto tempo. `stalled`: parou de dar sinal, e a linha chama atenção. */
export function NowLine({ task, stalled = false, lines = false }: {
  task: Pick<Task, "id">;
  stalled?: boolean;
  /** O texto ocupa até duas linhas, em vez de ser cortado na primeira. */
  lines?: boolean;
}) {
  const { t } = useTranslation();
  const events = useTaskActivity(task.id, true).data;
  const activity = currentActivity(events);
  const last = events?.at(-1)?.ts;
  const now = useNow(1000);
  const Icon = ACTIVITY_ICON[activity?.kind ?? "message"];
  // O nome de uma ferramenta MCP vem com o servidor na frente, que aqui só ocupa espaço.
  const text = activity ? activity.text.replace(/^mcp__\w+?__/, "").replace(/ · \{\}$/, "") || t(`board.activity.${activity.kind}`) : t("board.activity.starting");
  return (
    <span className={cx("flex w-full min-w-0 gap-1.5 text-xs", lines ? "items-start" : "items-center", stalled ? "text-waiting" : "text-running")} title={text}>
      <Icon aria-hidden className={cx("size-3.5 shrink-0", !stalled && "animate-pulse motion-reduce:animate-none")} />
      <span className="sr-only">{t(`board.activity.${activity?.kind ?? "starting"}`)}: </span>
      <span className={cx("min-w-0 font-mono", lines ? "line-clamp-2 break-words" : "truncate")}>{text}</span>
      {last && (
        <span className={cx("ms-auto shrink-0 tabular-nums", stalled ? "font-medium" : "text-muted-fg")}>
          {t("comms.flow.since", { time: elapsed(Math.max(1000, now - Date.parse(last))) })}
        </span>
      )}
    </span>
  );
}
