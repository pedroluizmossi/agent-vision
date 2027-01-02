import type { AgentKind, UsageRow } from "@/api";
import { rowCost, type CostDisplay } from "@/lib/cost";
import { usageCounter, withoutModelUse } from "@/lib/usage";

/** Desempenho de um agent (ou de um modelo dele) no período do uso. */
export interface AgentStat {
  /** `agent` ou `agent:modelo`; sem modelo informado, `null`. */
  key: string;
  agent: AgentKind;
  model: string | null;
  tasks: number;
  failed: number;
  /** Canceladas: entram em `tasks`, mas ficam fora da taxa. */
  cancelled: number;
  /**
   * Fração de 0 a 1 das execuções que terminaram sem falhar, entre as não canceladas. Não mede se a
   * entrega foi aceita. `null` quando todas foram canceladas (nada a medir).
   */
  noFailureRate: number | null;
  costUsd: number;
  avgCostUsd: number;
  /** Duração média por tarefa, em segundos. */
  avgDurationS: number;
}

export interface AgentStats {
  agents: AgentStat[];
  /** Os modelos mais usados, até `limit`. */
  models: AgentStat[];
}

export const TOP_MODELS = 5;

interface Totals {
  tasks: number;
  failed: number;
  cancelled: number;
  cost: number;
  duration: number;
  /** Conta uma vez a tarefa que aparece em mais de uma linha. */
  counter: ReturnType<typeof usageCounter>;
}

const emptyTotals = (): Totals => ({ tasks: 0, failed: 0, cancelled: 0, cost: 0, duration: 0, counter: usageCounter() });

function finish(key: string, agent: AgentKind, model: string | null, sum: Totals): AgentStat {
  const { tasks, failed, cancelled, cost, duration } = sum;
  const measured = Math.max(0, tasks - cancelled);
  return {
    key,
    agent,
    model,
    tasks,
    failed,
    cancelled,
    noFailureRate: measured ? Math.max(0, measured - failed) / measured : null,
    costUsd: cost,
    avgCostUsd: tasks ? cost / tasks : 0,
    avgDurationS: tasks ? duration / tasks : 0,
  };
}

// Mais tarefas primeiro; no empate, quem falhou menos e depois o nome, para a ordem não pular.
const byVolume = (a: AgentStat, b: AgentStat) =>
  b.tasks - a.tasks || a.failed - b.failed || a.key.localeCompare(b.key);

/** Soma as linhas de `GET /stats/usage` por agent e por agent + modelo. */
export function agentStats(rows: UsageRow[], limit = TOP_MODELS, mode: CostDisplay = "equivalent"): AgentStats {
  const agents = new Map<AgentKind, Totals>();
  const models = new Map<string, { agent: AgentKind; model: string | null; totals: Totals }>();
  const add = (into: Totals, row: UsageRow) => {
    const counts = into.counter(row);
    into.tasks += counts.tasks;
    into.failed += counts.failed;
    into.cancelled += counts.cancelled;
    into.cost += rowCost(row, mode);
    into.duration += row.duration_s;
  };
  for (const row of rows) {
    if (row.tasks <= 0 || !row.agent) continue;
    let agent = agents.get(row.agent);
    if (!agent) agents.set(row.agent, (agent = emptyTotals()));
    add(agent, row);
    if (withoutModelUse(row)) continue;
    const key = `${row.agent}:${row.model ?? ""}`;
    let model = models.get(key);
    if (!model) models.set(key, (model = { agent: row.agent, model: row.model, totals: emptyTotals() }));
    add(model.totals, row);
  }
  return {
    agents: [...agents].map(([agent, totals]) => finish(agent, agent, null, totals)).sort(byVolume),
    models: [...models]
      .map(([key, m]) => finish(key, m.agent, m.model, m.totals))
      .sort(byVolume)
      .slice(0, Math.max(0, limit)),
  };
}
