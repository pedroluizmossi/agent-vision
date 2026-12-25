import { panelsAsText } from "@/lib/agent-panel-text";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ChevronRightIcon } from "lucide-react";
import type { Project, Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { costText, isApprox, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { useProjects, useSourceTasks } from "@/lib/daemon";
import { age, basename, dateTime, duration, money } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { plainText } from "@/lib/work-item-list";
import { taskName } from "@/lib/task-name";
import { summarizeSourceTasks, type ItemSource, type SourceTasksSummary } from "@/lib/work-items";
import { AgentChip, StatusBadge, StatusDot } from "../StatusBadge";

/** Na lista: quantas tarefas saíram do item e em que pé estão; sem nenhuma, só quem o citou. */
export function RunLabel({ summary, now }: { summary: SourceTasksSummary; now: number }) {
  const { t } = useTranslation();
  if (!summary.status) return <span className="text-muted-fg text-xs">{t("workItems.mentionCount", { count: summary.mentions.length })}</span>;
  const running = summary.tasks.find((task) => task.status === "running");
  return (
    <span className="inline-flex items-center gap-1.5 text-xs font-medium">
      <StatusDot status={summary.status} small />
      {running?.started_at && summary.count === 1
        ? t("workItems.runningFor", { time: age(running.started_at, now) })
        : t("workItems.runCount", { count: summary.count, status: t(`task.status.${summary.status}`) })}
    </span>
  );
}

/** As tarefas do item aberto. A consulta é dele: um item aberto por outro pode não estar na lista. */
export function useItemRuns(projectId: string, source: ItemSource | undefined, id: string) {
  const tasks = useSourceTasks(projectId, source, [id]);
  return { summary: summarizeSourceTasks(tasks.data ?? [], source).get(id), pending: tasks.isPending, failed: tasks.isError };
}

/** "2 tarefas · 9 turnos · 1 subtarefa · ~US$ 1,20". O custo soma as subtarefas; sem custo informado, não aparece. */
export function RunTotals({ summary }: { summary: SourceTasksSummary }) {
  const { t } = useTranslation();
  const mode = useCostDisplay();
  const all = [...summary.tasks, ...summary.subtasks];
  const costs = all.map((task) => taskCost(task, mode)).filter((cost): cost is number => cost !== null);
  const total = costs.reduce((sum, cost) => sum + cost, 0);
  const partial = costs.length < all.length;
  const cost = `${all.some((task) => isApprox(taskParts(task), mode)) ? "~" : ""}${money(total)}`;
  const turns = all.reduce((sum, task) => sum + task.turns, 0);
  return (
    <p className="text-muted-fg text-xs tabular-nums">
      {[
        t("workItems.turns", { count: turns }),
        summary.subtasks.length > 0 && t("workItems.subtasks", { count: summary.subtasks.length }),
        costs.length > 0 && (partial ? t("workItems.costPartial", { cost }) : cost),
      ].filter(Boolean).join(" · ")}
    </p>
  );
}

export function RunList({ tasks }: { tasks: readonly Task[] }) {
  const projects = useProjects().data ?? [];
  const now = useNow(tasks.some((task) => task.status === "running") ? 1000 : 60_000);
  return (
    <ul className="border-line divide-line bg-muted/40 flex flex-col divide-y overflow-hidden rounded-md border">
      {tasks.map((task) => <RunRow key={task.id} task={task} projects={projects} now={now} />)}
    </ul>
  );
}

function RunRow({ task, projects, now }: { task: Task; projects: Project[]; now: number }) {
  const { t } = useTranslation();
  const mode = useCostDisplay();
  const branch = task.worktree?.branch;
  const meta = [
    projectOf(task.origin_dir ?? task.cwd, projects)?.name ?? basename(task.cwd),
    t("workItems.turns", { count: task.turns }),
    // O daemon guarda o início e o fim do último turno, não os de todos.
    task.started_at && (task.turns > 1 ? t("workItems.lastTurn", { time: duration(task, now) }) : duration(task, now)),
    costText(taskParts(task), mode),
  ].filter(Boolean).join(" · ");
  const summary = task.summary ? plainText(panelsAsText(task.summary)) : "";
  return (
    <li>
      <Link
        to="/tasks/$taskId"
        params={{ taskId: task.id }}
        search={(s) => s}
        className="hover:bg-muted flex w-full min-w-0 items-center gap-2 px-3 py-2 text-start text-sm no-underline"
      >
        <span className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
            <StatusBadge status={task.status} className="shrink-0" />
            <span className="min-w-0 flex-1 truncate font-medium">{taskName(task)}</span>
            <time dateTime={task.created_at} title={dateTime(task.created_at)} className="text-muted-fg shrink-0 text-xs tabular-nums">
              {dateTime(task.created_at)}
            </time>
          </span>
          <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs">
            <AgentChip agent={task.agent} />
            <span className="tabular-nums">{meta}</span>
            {branch && <code className="min-w-0 truncate font-mono">{branch}</code>}
          </span>
          {summary && <span className="text-muted-fg line-clamp-2 text-xs break-words">{summary}</span>}
        </span>
        <ChevronRightIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
      </Link>
    </li>
  );
}
