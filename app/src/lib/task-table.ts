import type { Task } from "@/api";

export const SORT_KEYS = ["created", "cost", "duration", "status", "agent"] as const;
export type SortKey = (typeof SORT_KEYS)[number];
export type Sort = { key: SortKey; dir: "asc" | "desc" };

/** Segundos que a tarefa rodou; `null` se ainda não começou. */
export function runSeconds(task: Task, now: number): number | null {
  if (!task.started_at) return null;
  const end = task.finished_at ? Date.parse(task.finished_at) : now;
  return Math.max(0, (end - Date.parse(task.started_at)) / 1000);
}

/** Ordena uma cópia; valores ausentes vão para o fim nos dois sentidos. */
export function sortTasks(tasks: Task[], sort: Sort, now: number): Task[] {
  const value = (t: Task): number | string | null => {
    switch (sort.key) {
      case "created": return Date.parse(t.created_at);
      case "cost": return t.cost_usd;
      case "duration": return runSeconds(t, now);
      case "status": return t.status;
      case "agent": return t.agent;
    }
  };
  const sign = sort.dir === "asc" ? 1 : -1;
  return [...tasks].sort((a, b) => {
    const x = value(a);
    const y = value(b);
    if (x == null && y == null) return 0;
    if (x == null) return 1;
    if (y == null) return -1;
    return (x < y ? -1 : x > y ? 1 : 0) * sign;
  });
}

export const TABLE_PERIODS = ["all", "today", "week", "month"] as const;
export type TablePeriod = (typeof TABLE_PERIODS)[number];

/** Filtra pelo texto (prompt, função, id) e pelo período de criação (dia local). */
export function filterTasks(tasks: Task[], text: string, period: TablePeriod, now: Date): Task[] {
  const q = text.trim().toLowerCase();
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const since = period === "today" ? start : period === "week" ? start - 6 * 86_400_000 : period === "month" ? start - 29 * 86_400_000 : -Infinity;
  return tasks.filter((t) =>
    Date.parse(t.created_at) >= since
    && (!q || t.prompt.toLowerCase().includes(q) || (t.role ?? "").toLowerCase().includes(q) || t.id.startsWith(q)),
  );
}
