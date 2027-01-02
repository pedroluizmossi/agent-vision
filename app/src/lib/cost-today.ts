import type { UsageRow } from "@/api";
import { rowCost, useCostDisplay, type CostDisplay } from "@/lib/cost";
import { projectOf } from "@/lib/projects";
import { useScope } from "@/lib/workspaces";
import { useProjects, useUsage } from "@/lib/daemon";
import { usageCounter } from "@/lib/usage";

/** Dia local `AAAA-MM-DD` de `now`, como o daemon devolve as linhas de uso. */
function localDayKey(now: number): string {
  const d = new Date(now);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/**
 * Custo de hoje das linhas de `GET /stats/usage` (tarefas ou sessões locais das CLIs), pelo momento do
 * consumo, como a tela Uso: uma tarefa criada ontem e retomada hoje entra com o que gastou hoje.
 * `total` é `null` quando nada de hoje tem custo. `count` são as tarefas (ou sessões) distintas das
 * linhas com custo, como nos totais da tela Uso: a que usou dois modelos no dia conta uma vez.
 */
export function usageCostToday(
  rows: readonly UsageRow[], now: number, mode: CostDisplay = "equivalent",
): { total: number | null; count: number } {
  const day = localDayKey(now);
  let total: number | null = null;
  let count = 0;
  const counter = usageCounter();
  for (const row of rows) {
    if (row.day !== day) continue;
    const value = rowCost(row, mode);
    if (value <= 0) continue;
    total = (total ?? 0) + value;
    count += counter(row).tasks;
  }
  return { total, count };
}

/**
 * Custo de hoje da visão geral e do cabeçalho: o uso agregado pelo daemon das tarefas e das sessões locais
 * das CLIs, no custo mostrado. A consulta de uso das tarefas é relida quando o custo de uma tarefa muda
 * (`upsertTask` em `lib/daemon.ts`), então acompanha a conversa ao vivo.
 */
export function useCostToday(now: number) {
  const mode = useCostDisplay();
  const scope = useScope();
  const projects = useProjects().data;
  const scoped = (rows: UsageRow[] = []) => !scope.param ? rows :
    projects ? rows.filter(row => scope.includes(projectOf(row.cwd, projects)?.id)) : [];
  const tasks = usageCostToday(scoped(useUsage(1).data), now, mode);
  const sessions = usageCostToday(scoped(useUsage(1, "sessions").data), now, mode);
  const total = tasks.total == null && sessions.total == null ? null : (tasks.total ?? 0) + (sessions.total ?? 0);
  return { total, tasks: tasks.count, sessions: sessions.count };
}
