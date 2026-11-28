// O custo que o app mostra, numa regra só para todas as telas. Com `equivalent` (o padrão), o valor é
// o gasto mais o equivalente em API dos planos por assinatura, o mesmo consumo que conta nos tetos do
// daemon; com `spent`, só o gasto real. O valor vem com `~` quando é aproximado: tem equivalente em API
// ou foi estimado pelo preço do modelo.
import type { PresetUsage, SessionStats, Task, TaskEstimate, UsageRow } from "@/api";
import { money } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import type { CostDisplay } from "@/lib/user-settings";

export type { CostDisplay };

/** Gasto e equivalente em API de uma tarefa, sessão ou linha de uso. */
export interface CostParts {
  spent: number | null | undefined;
  api: number | null | undefined;
  /** O gasto foi calculado pelos tokens. */
  estimated?: boolean;
}

/** Valor mostrado; `null` quando não há custo nenhum. */
export function shownCost(parts: CostParts, mode: CostDisplay): number | null {
  if (mode === "spent") return parts.spent ?? null;
  if (parts.spent == null && parts.api == null) return null;
  return (parts.spent ?? 0) + (parts.api ?? 0);
}

/** O valor mostrado é aproximado (equivalente em API ou estimado pelo preço). */
export function isApprox(parts: CostParts, mode: CostDisplay): boolean {
  return (mode === "equivalent" && (parts.api ?? 0) > 0) || (!!parts.estimated && (parts.spent ?? 0) > 0);
}

/** Texto do custo (`~US$ 1,20` quando aproximado); `null` sem custo. */
export function costText(parts: CostParts, mode: CostDisplay): string | null {
  const value = shownCost(parts, mode);
  if (value == null) return null;
  return `${isApprox(parts, mode) ? "~" : ""}${money(value)}`;
}

export const taskParts = (task: Pick<Task, "cost_usd" | "api_equivalent_usd" | "cost_estimated">): CostParts => ({
  spent: task.cost_usd,
  api: task.api_equivalent_usd,
  estimated: task.cost_estimated,
});

export const sessionParts = (stats: Pick<SessionStats, "cost_usd" | "api_equivalent_usd" | "cost_estimated">): CostParts => ({
  spent: stats.cost_usd,
  api: stats.api_equivalent_usd,
  estimated: stats.cost_estimated,
});

/** Custo mostrado de uma tarefa. */
export function taskCost(task: Pick<Task, "cost_usd" | "api_equivalent_usd">, mode: CostDisplay): number | null {
  return shownCost({ spent: task.cost_usd, api: task.api_equivalent_usd }, mode);
}

/** Custo mostrado de uma linha de uso (sempre um número: a linha soma zero quando não há custo). */
export function rowCost(row: Pick<UsageRow, "cost_usd" | "api_equivalent_usd">, mode: CostDisplay): number {
  return mode === "spent" ? row.cost_usd : row.cost_usd + (row.api_equivalent_usd ?? 0);
}

/** Custo mostrado do uso de um preset. */
export function presetCost(usage: Pick<PresetUsage, "cost_usd" | "api_equivalent_usd">, mode: CostDisplay): number {
  return rowCost(usage, mode);
}

/** Percentis de custo da estimativa no modo escolhido. */
export function estimateCost(estimate: TaskEstimate, mode: CostDisplay): { p50: number | null; p90: number | null } {
  return mode === "spent"
    ? { p50: estimate.cost_p50, p90: estimate.cost_p90 }
    : { p50: estimate.consumed_p50 ?? estimate.cost_p50, p90: estimate.consumed_p90 ?? estimate.cost_p90 };
}

/** O modo em vigor, das configurações do app. */
export function useCostDisplay(): CostDisplay {
  return useUserSettings().costDisplay;
}
