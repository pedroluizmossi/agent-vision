import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { useCostliestTasks } from "@/lib/daemon";
import { cost, money, relative } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { useNow } from "@/hooks/use-now";
import { AgentChip } from "./StatusBadge";

/** As tarefas que mais custaram no período, com link para cada uma. */
export function CostliestTasks({ days }: { days: number }) {
  const { t } = useTranslation();
  const tasks = useCostliestTasks(days).data ?? [];
  const now = useNow(60_000);
  if (tasks.length === 0) return null;
  return (
    <section aria-labelledby="costliest-tasks" className="flex min-w-0 flex-col gap-2">
      <h2 id="costliest-tasks" className="text-sm font-semibold">{t("usage.top.title")}</h2>
      <ol className="border-line divide-line flex flex-col divide-y rounded-lg border text-sm">
        {tasks.map((task) => {
          const spent = task.cost_usd ?? 0;
          const value = spent > 0
            ? (task.cost_estimated ? `~${cost(spent)}` : cost(spent))
            : t("usage.apiEquivalentValue", { cost: money(task.api_equivalent_usd ?? 0) });
          return (
            <li key={task.id} className="flex min-w-0 items-center gap-3 px-3 py-2">
              <AgentChip agent={task.agent} />
              <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="min-w-0 flex-1 truncate hover:underline">
                {taskTitle(task).split("\n", 1)[0]}
              </Link>
              <span className="text-muted-fg shrink-0 text-xs">{relative(task.created_at, now)}</span>
              <span className="shrink-0 font-medium tabular-nums"
                title={spent > 0 ? undefined : t("usage.top.apiHint")}>{value}</span>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
