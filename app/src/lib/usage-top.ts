import type { SessionStats, Task } from "@/api";

/** Um item da lista "mais caros": uma tarefa do av ou uma sessão local das CLIs. */
export type CostlyItem =
  | { kind: "task"; task: Task; spent: number; api: number; estimated: boolean }
  | { kind: "session"; stats: SessionStats; spent: number; api: number; estimated: boolean };

import type { CostDisplay } from "@/lib/cost";

const total = (item: CostlyItem, mode: CostDisplay) => (mode === "spent" ? item.spent : item.spent + item.api);

/** Meia-noite local do primeiro dia do período de `days` dias até hoje. */
export function periodStart(days: number, now: Date): number {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() - (days - 1)).getTime();
}

/**
 * Tarefas e sessões que mais custaram (pelo custo mostrado: gasto + equivalente em API, ou só o gasto), da
 * mais cara. Uma sessão entra
 * quando teve uso no período; o valor é o da sessão inteira.
 */
export function costliest(
  tasks: Task[], sessions: SessionStats[], days: number, now: Date, limit: number, mode: CostDisplay = "equivalent",
): CostlyItem[] {
  const since = periodStart(days, now);
  const items: CostlyItem[] = [
    ...tasks.map((task): CostlyItem => ({
      kind: "task", task, spent: task.cost_usd ?? 0, api: task.api_equivalent_usd ?? 0, estimated: !!task.cost_estimated,
    })),
    ...sessions
      .filter((s) => s.last_at != null && Date.parse(s.last_at) >= since)
      .map((stats): CostlyItem => ({
        kind: "session", stats, spent: stats.cost_usd ?? 0, api: stats.api_equivalent_usd ?? 0, estimated: stats.cost_estimated,
      })),
  ];
  return items.filter((item) => total(item, mode) > 0).sort((a, b) => total(b, mode) - total(a, mode)).slice(0, limit);
}
