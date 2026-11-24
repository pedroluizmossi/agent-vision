import type { Task } from "@/api";

/** Início e fim (exclusivo) do dia de `now` no fuso local; o dia pode ter 23 ou 25 h no horário de verão. */
function localDay(now: number): [number, number] {
  const day = new Date(now);
  day.setHours(0, 0, 0, 0);
  const start = day.getTime();
  day.setDate(day.getDate() + 1);
  return [start, day.getTime()];
}

/**
 * Soma o `cost_usd` das tarefas criadas hoje (fuso local). `null` quando nenhuma delas tem
 * custo, para o cabeçalho não mostrar "US$ 0,00" antes de haver gasto.
 */
export function costToday(tasks: readonly Task[], now: number = Date.now()): number | null {
  const [start, end] = localDay(now);
  let total: number | null = null;
  for (const task of tasks) {
    if (task.cost_usd == null) continue;
    const created = Date.parse(task.created_at);
    if (!(created >= start && created < end)) continue;
    total = (total ?? 0) + task.cost_usd;
  }
  return total;
}
