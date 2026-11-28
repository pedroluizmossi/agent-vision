import type { Task, UsageRow } from "@/api";
import { rowCost, taskCost, useCostDisplay, type CostDisplay } from "@/lib/cost";
import { useUsage } from "@/lib/daemon";

/** Início e fim (exclusivo) do dia de `now` no fuso local; o dia pode ter 23 ou 25 h no horário de verão. */
function localDay(now: number): [number, number] {
  const day = new Date(now);
  day.setHours(0, 0, 0, 0);
  const start = day.getTime();
  day.setDate(day.getDate() + 1);
  return [start, day.getTime()];
}

/** Dia local `AAAA-MM-DD` de `now`, como o daemon devolve as linhas de uso. */
function localDayKey(now: number): string {
  const d = new Date(now);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** As tarefas criadas hoje (fuso local) que têm custo no modo escolhido. */
function paidToday(tasks: readonly Task[], now: number, mode: CostDisplay): Task[] {
  const [start, end] = localDay(now);
  return tasks.filter((task) => {
    const created = Date.parse(task.created_at);
    return taskCost(task, mode) != null && created >= start && created < end;
  });
}

/**
 * Soma o custo mostrado (ver `lib/cost.ts`) das tarefas criadas hoje (fuso local). `null` quando nenhuma
 * delas tem custo, para o cabeçalho não mostrar "US$ 0,00" antes de haver gasto.
 */
export function costToday(tasks: readonly Task[], now: number = Date.now(), mode: CostDisplay = "equivalent"): number | null {
  const paid = paidToday(tasks, now, mode);
  return paid.length ? paid.reduce((sum, task) => sum + (taskCost(task, mode) ?? 0), 0) : null;
}

/**
 * Custo das sessões locais das CLIs com uso hoje, das linhas de `GET /stats/usage?source=sessions`.
 * `total` é `null` quando nenhuma sessão de hoje tem custo; `count` são as sessões que entraram.
 */
export function sessionCostToday(
  rows: readonly UsageRow[], now: number, mode: CostDisplay = "equivalent",
): { total: number | null; count: number } {
  const day = localDayKey(now);
  let total: number | null = null;
  let count = 0;
  for (const row of rows) {
    if (row.day !== day) continue;
    const value = rowCost(row, mode);
    if (value <= 0) continue;
    total = (total ?? 0) + value;
    count += row.tasks;
  }
  return { total, count };
}

/**
 * Custo de hoje da visão geral e do cabeçalho: as tarefas carregadas (ao vivo pelo WebSocket) mais as
 * sessões locais das CLIs (do uso agregado pelo daemon), no custo mostrado.
 */
export function useCostToday(tasks: readonly Task[] | undefined, now: number) {
  const mode = useCostDisplay();
  const rows = useUsage(1, "sessions").data;
  const fromTasks = costToday(tasks ?? [], now, mode);
  const sessions = sessionCostToday(rows ?? [], now, mode);
  const total = fromTasks == null && sessions.total == null ? null : (fromTasks ?? 0) + (sessions.total ?? 0);
  return { total, tasks: paidToday(tasks ?? [], now, mode).length, sessions: sessions.count };
}
