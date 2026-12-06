import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { createTooltipController, Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import type { RecentRun, Task } from "@/api";
import { StatusBadge, StatusDot } from "@/components/StatusBadge";
import { runSource } from "@/lib/bots";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { dateTime, relative } from "@/lib/format";
import { taskName } from "@/lib/task-name";
import { useNow } from "@/hooks/use-now";

/** Uma execução (de um bot ou de um agendamento): o estado, o título com link para a tarefa, o custo e quando. */
export function RunRow({ task, showSource = true }: { task: Task; showSource?: boolean }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const mode = useCostDisplay();
  const cost = costText(taskParts(task), mode);
  const title = taskName(task);
  const at = task.started_at ?? task.created_at;
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
      <StatusBadge status={task.status} />
      <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="hover:text-primary min-w-0 flex-1 truncate text-sm font-medium" title={title}>
        {title}
      </Link>
      {showSource && <span className="border-line text-muted-fg rounded-pill border px-2 text-xs leading-5">{t(`bots.source.${runSource(task)}`)}</span>}
      {cost && <span className="text-muted-fg text-xs tabular-nums">{cost}</span>}
      <span className="text-muted-fg text-xs tabular-nums" title={dateTime(at)}>{relative(at, now)}</span>
    </li>
  );
}

/**
 * As últimas execuções do bot como bolinhas na cor do estado, da mais antiga à mais nova; cada uma leva à tarefa
 * e diz, no nome e na dica, o título, o estado e quando. Vêm do resumo dos bots (`BotSummary.recent`).
 */
export function RecentRuns({ runs, botName }: { runs: readonly RecentRun[] | undefined; botName: string }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const mode = useCostDisplay();
  const [tooltip] = useState(() => createTooltipController<RecentRun>());
  // Daemon antigo não manda `recent`.
  const list = [...(runs ?? [])].reverse();
  const describe = (run: RecentRun) =>
    t("bots.card.runLabel", { title: run.title, status: t(`task.status.${run.status}`), when: relative(run.created_at, now) });
  if (list.length === 0) return null;
  return (
    <div className="flex items-center gap-2 text-xs">
      <span className="text-muted-fg">{t("bots.card.recent")}</span>
      <ol aria-label={t("bots.card.recentList", { name: botName })} className="flex items-center gap-1">
        {list.map((run) => (
          <li key={run.id} className="flex">
            <TooltipTrigger
              controller={tooltip}
              payload={run}
              aria-label={describe(run)}
              render={<Link to="/tasks/$taskId" params={{ taskId: run.id }} />}
              className="hover:bg-muted focus-visible:bg-muted flex size-5 min-h-0 min-w-0 items-center justify-center rounded-pill border-transparent bg-transparent p-0 shadow-none"
            >
              <StatusDot status={run.status} />
            </TooltipTrigger>
          </li>
        ))}
      </ol>
      <Tooltip controller={tooltip}>
        <TooltipContent<RecentRun> className="max-w-xs text-xs">
          {(state) => {
            const run = state.payload;
            if (!run) return null;
            const cost = costText(taskParts(run), mode);
            return (
              <span className="flex flex-col gap-0.5">
                <span className="font-medium break-words">{run.title}</span>
                <span>{[t(`task.status.${run.status}`), relative(run.created_at, now), dateTime(run.created_at), cost].filter(Boolean).join(" · ")}</span>
              </span>
            );
          }}
        </TooltipContent>
      </Tooltip>
    </div>
  );
}
