import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { createTooltipController, Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import type { Task } from "@/api";
import { StatusBadge, StatusDot } from "@/components/StatusBadge";
import { runSource } from "@/lib/bots";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { useBotRecentRuns } from "@/lib/daemon";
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
 * e diz, no nome e na dica, o título, o estado e quando. Só busca com `enabled` (o cartão à vista que já rodou).
 */
export function RecentRuns({ botId, botName, enabled }: { botId: string; botName: string; enabled: boolean }) {
  const { t } = useTranslation();
  const runs = useBotRecentRuns(botId, enabled);
  const now = useNow(60_000);
  const mode = useCostDisplay();
  const [tooltip] = useState(() => createTooltipController<Task>());
  const list = [...(runs.data ?? [])].reverse();
  const describe = (task: Task) => {
    const at = task.started_at ?? task.created_at;
    return t("bots.card.runLabel", { title: taskName(task), status: t(`task.status.${task.status}`), when: relative(at, now) });
  };
  if (list.length === 0) return null;
  return (
    <div className="flex items-center gap-2 text-xs">
      <span className="text-muted-fg">{t("bots.card.recent")}</span>
      <ol aria-label={t("bots.card.recentList", { name: botName })} className="flex items-center gap-1">
        {list.map((task) => (
          <li key={task.id} className="flex">
            <TooltipTrigger
              controller={tooltip}
              payload={task}
              aria-label={describe(task)}
              render={<Link to="/tasks/$taskId" params={{ taskId: task.id }} />}
              className="hover:bg-muted focus-visible:bg-muted flex size-5 min-h-0 min-w-0 items-center justify-center rounded-pill border-transparent bg-transparent p-0 shadow-none"
            >
              <StatusDot status={task.status} />
            </TooltipTrigger>
          </li>
        ))}
      </ol>
      <Tooltip controller={tooltip}>
        <TooltipContent<Task> className="max-w-xs text-xs">
          {(state) => {
            const task = state.payload;
            if (!task) return null;
            const cost = costText(taskParts(task), mode);
            const at = task.started_at ?? task.created_at;
            return (
              <span className="flex flex-col gap-0.5">
                <span className="font-medium break-words">{taskName(task)}</span>
                <span>{[t(`task.status.${task.status}`), relative(at, now), dateTime(at), cost].filter(Boolean).join(" · ")}</span>
              </span>
            );
          }}
        </TooltipContent>
      </Tooltip>
    </div>
  );
}
