import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import type { UsageSource } from "@/api";
import { useCostliestTasks } from "@/lib/daemon";
import { cost, money, relative } from "@/lib/format";
import { sessionKey, useProjectSessions, useSessionStatsMap } from "@/lib/sessions";
import { taskTitle } from "@/lib/task-actions";
import { costliest, type CostlyItem } from "@/lib/usage-top";
import { costText, useCostDisplay } from "@/lib/cost";
import { useNow } from "@/hooks/use-now";
import { AgentChip } from "./StatusBadge";
import { AgentFace, TaskMark } from "./TaskFace";

const LIMIT = 8;

/** As tarefas e/ou sessões locais que mais custaram no período, conforme a origem, com link para cada uma. */
export function CostliestTasks({ days, source }: { days: number; source: UsageSource }) {
  const { t } = useTranslation();
  const withTasks = source !== "sessions";
  const withSessions = source !== "tasks";
  const tasks = useCostliestTasks(days, LIMIT, withTasks).data;
  const stats = useSessionStatsMap().data;
  const sessions = useProjectSessions().data?.sessions;
  const now = useNow(60_000);
  const titles = useMemo(() => new Map((sessions ?? []).map((s) => [sessionKey(s.agent, s.id), s.title])), [sessions]);
  const costMode = useCostDisplay();
  const items = useMemo(
    () => costliest(withTasks ? tasks ?? [] : [], withSessions && stats ? [...stats.values()] : [], days, new Date(now), LIMIT, costMode),
    [tasks, stats, withTasks, withSessions, days, now, costMode],
  );
  if (items.length === 0) return null;
  return (
    <section aria-labelledby="costliest-tasks" className="flex min-w-0 flex-col gap-2">
      <h2 id="costliest-tasks" className="text-sm font-semibold">{t(`usage.top.title.${source}`)}</h2>
      <ol className="border-line divide-line flex flex-col divide-y rounded-lg border text-sm">
        {items.map((item) => (
          <CostlyRow key={item.kind === "task" ? item.task.id : sessionKey(item.stats.agent, item.stats.id)}
            item={item} now={now} sessionTitle={item.kind === "session" ? titles.get(sessionKey(item.stats.agent, item.stats.id)) : undefined} />
        ))}
      </ol>
    </section>
  );
}

function CostlyRow({ item, now, sessionTitle }: { item: CostlyItem; now: number; sessionTitle?: string | null }) {
  const { t } = useTranslation();
  const costMode = useCostDisplay();
  const value = costMode === "equivalent"
    ? costText({ spent: item.spent, api: item.api, estimated: item.estimated }, costMode)
    : item.spent > 0
      ? (item.estimated ? `~${cost(item.spent)}` : cost(item.spent))
      : t("usage.apiEquivalentValue", { cost: money(item.api) });
  const when = item.kind === "task" ? item.task.created_at : item.stats.last_at;
  const hint = [item.kind === "session" ? t("usage.top.sessionHint") : null, item.spent > 0 ? null : t("usage.top.apiHint")]
    .filter(Boolean).join(" · ") || undefined;
  return (
    <li className="flex min-w-0 items-center gap-3 px-3 py-2">
      {item.kind === "task" ? <TaskMark task={item.task} /> : <AgentFace agent={item.stats.agent} size="xs" />}
      <AgentChip agent={item.kind === "task" ? item.task.agent : item.stats.agent} />
      {item.kind === "task" ? (
        <Link to="/tasks/$taskId" params={{ taskId: item.task.id }} className="min-w-0 flex-1 truncate hover:underline">
          {taskTitle(item.task).split("\n", 1)[0]}
        </Link>
      ) : (
        <span className="flex min-w-0 flex-1 items-center gap-2">
          <span className="text-muted-fg border-line shrink-0 rounded-sm border px-1 text-[10px] uppercase">{t("usage.top.session")}</span>
          <Link to="/sessions/$agent/$sessionId" params={{ agent: item.stats.agent, sessionId: item.stats.id }}
            className="min-w-0 truncate hover:underline">
            {sessionTitle?.split("\n", 1)[0] || t("session.untitled")}
          </Link>
        </span>
      )}
      {when && <span className="text-muted-fg shrink-0 text-xs">{relative(when, now)}</span>}
      <span className="shrink-0 font-medium tabular-nums" title={hint}>{value}</span>
    </li>
  );
}
