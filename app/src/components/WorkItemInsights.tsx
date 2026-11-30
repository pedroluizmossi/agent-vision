import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { CircleAlertIcon, CopyIcon, GitBranchIcon, GitForkIcon, ListChecksIcon, ListPlusIcon, TimerIcon } from "lucide-react";
import { costText, useCostDisplay } from "@/lib/cost";
import { useTasks } from "@/lib/daemon";
import { count, elapsed } from "@/lib/format";
import { workItemInsights, type InsightStatusCounts, type WorkItemInsight, type WorkItemInsightsInput } from "@/lib/work-item-insights";

const icons = {
  missing_criteria: ListChecksIcon,
  missing_children: ListPlusIcon,
  dependents: GitForkIcon,
  pending_dependencies: CircleAlertIcon,
  children_progress: GitBranchIcon,
  possible_duplicates: CopyIcon,
  runs: TimerIcon,
} satisfies Record<WorkItemInsight["kind"], typeof TimerIcon>;

export function WorkItemInsights({ draft, backlog, itemId }: Omit<WorkItemInsightsInput, "executions">) {
  const { t, i18n } = useTranslation();
  const costDisplay = useCostDisplay();
  // O painel observa a lista já carregada pelo app, sem disparar uma consulta.
  const { data: tasks, hasNextPage } = useTasks(false);
  const complete = tasks !== undefined && !hasNextPage;
  const byId = useMemo(() => new Map(tasks?.map((task) => [task.id, task])), [tasks]);
  const insights = useMemo(() => workItemInsights({
    draft, backlog, itemId, executions: { byId, now: Date.now(), complete },
  }), [draft, backlog, itemId, byId, complete]);
  if (insights.length === 0) return null;

  const list = new Intl.ListFormat(i18n.resolvedLanguage);
  const statuses = (counts: InsightStatusCounts) => list.format(Object.entries(counts).map(([status, total]) =>
    t("plannedWork.insights.statusCount", { total: count(total), status: t(`plannedWork.status.${status}`) })));
  const text = (insight: WorkItemInsight) => {
    switch (insight.kind) {
      case "missing_criteria": return t("plannedWork.insights.missingCriteria");
      case "missing_children": return t(`plannedWork.insights.missingChildren.${insight.childKind}`);
      case "dependents":
      case "possible_duplicates": return t(`plannedWork.insights.${insight.kind}`, {
        items: list.format(insight.items.map(({ title }) => title)),
      });
      case "pending_dependencies": return t("plannedWork.insights.pendingDependencies", {
        items: list.format(insight.items.map(({ title, status }) =>
          t("plannedWork.insights.itemStatus", { title, status: t(`plannedWork.status.${status}`) }))),
      });
      case "children_progress": {
        const children = t("plannedWork.insights.childrenProgress", { statuses: statuses(insight.children) });
        const grandchildren = statuses(insight.grandchildren);
        return grandchildren
          ? t("plannedWork.insights.familyProgress", { children, statuses: grandchildren })
          : children;
      }
      case "runs": {
        const { count: found, missing, cost, durationMs } = insight;
        const runs = { count: found, total: count(found) };
        return [
          missing > 0 ? t("plannedWork.insights.runsAtLeast", runs) : t("plannedWork.insights.runs", runs),
          costText(cost, costDisplay),
          durationMs === null ? null : elapsed(durationMs),
          missing > 0 ? t("plannedWork.insights.runsMissing", { count: missing, total: count(missing) }) : null,
        ].filter((part) => part !== null).join(" · ");
      }
    }
  };

  return (
    <section aria-label={t("plannedWork.insights.label")} className="rounded-md border border-line bg-muted p-3 text-xs text-muted-fg">
      <ul role="list" className="flex flex-col gap-1 tabular-nums">
        {insights.map((insight) => {
          const Icon = icons[insight.kind];
          const label = text(insight);
          return (
            <li key={insight.kind} className="flex items-center gap-2">
              <Icon aria-hidden className="size-3.5 shrink-0" />
              <span className="truncate" title={label}>{label}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
