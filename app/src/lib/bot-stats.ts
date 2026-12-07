// Números da tela do bot (sugestão 7 da issue #57): saem das execuções que o app já lê (`useBotRuns`), sem rota nova.
import { isSettled, succeeded, type Task } from "@/api";
import { taskCost, type CostDisplay } from "@/lib/cost";

/** De onde veio uma execução, para a contagem: conversa ou tarefa (com mãe), terminal, agenda, evento ou pedido direto. */
export type RunOrigin = "conversation" | "terminal" | "schedule" | "event" | "direct";

export const RUN_ORIGINS: RunOrigin[] = ["conversation", "terminal", "schedule", "event", "direct"];

export type BotStats = {
  runs: number;
  /** As que terminaram (o trabalho assentou). */
  settled: number;
  /** Das assentadas, as que deram certo (`succeeded`); `null` sem nenhuma assentada. */
  successRate: number | null;
  /** Custo médio das execuções com custo conhecido; `null` sem nenhuma. */
  averageCost: number | null;
  origins: Record<RunOrigin, number>;
};

export function runOrigin(task: Pick<Task, "meta" | "parent_id">): RunOrigin {
  const meta = task.meta ?? {};
  if (task.parent_id) return "conversation";
  if (meta["bot.terminal"]) return "terminal";
  const source = meta["bot.source"];
  if (meta["schedule.id"] || source === "schedule") return "schedule";
  if (source && source !== "manual") return "event";
  return "direct";
}

/** `mode`: a preferência "Custo mostrado", como nos cartões das execuções (assinatura vale o equivalente da API). */
export function botStats(runs: readonly Task[], mode: CostDisplay = "spent"): BotStats {
  const settled = runs.filter((run) => isSettled(run.status));
  const costs = runs.map((run) => taskCost(run, mode)).filter((cost): cost is number => cost != null);
  const origins = Object.fromEntries(RUN_ORIGINS.map((o) => [o, 0])) as Record<RunOrigin, number>;
  for (const run of runs) origins[runOrigin(run)] += 1;
  return {
    runs: runs.length,
    settled: settled.length,
    successRate: settled.length ? settled.filter((run) => succeeded(run.status)).length / settled.length : null,
    averageCost: costs.length ? costs.reduce((a, b) => a + b, 0) / costs.length : null,
    origins,
  };
}
