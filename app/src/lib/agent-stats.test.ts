import { expect, test } from "vitest";
import type { UsageRow } from "@/api";
import { agentStats } from "@/lib/agent-stats";
import { usageRowDefaults } from "@/test/fixtures";

const row = (extra: Partial<UsageRow>): UsageRow => ({ ...usageRowDefaults,
  day: "2026-11-24", agent: "claude_code", model: "opus", cwd: "/p", tasks: 1, failed: 0, cost_usd: 0, duration_s: 0, ...extra,
});

test("soma por agent: taxa sem falha, custo médio e duração média", () => {
  const { agents } = agentStats([
    row({ tasks: 3, failed: 1, cost_usd: 3, duration_s: 300 }),
    row({ day: "2026-11-23", model: "sonnet", tasks: 1, failed: 0, cost_usd: 1, duration_s: 100 }),
    row({ agent: "codex", model: null, tasks: 2, failed: 2, cost_usd: 0, duration_s: 60 }),
  ]);
  expect(agents.map((a) => a.agent)).toEqual(["claude_code", "codex"]);
  const [claude, codex] = agents;
  expect(claude).toMatchObject({ tasks: 4, failed: 1, cancelled: 0, noFailureRate: 0.75, costUsd: 4, avgCostUsd: 1, avgDurationS: 100 });
  expect(codex).toMatchObject({ tasks: 2, failed: 2, noFailureRate: 0, avgCostUsd: 0, avgDurationS: 30 });
});

test("por modelo separa o uso sem modelo, deixa de fora quem não consumiu, junta os dias e fica com os mais usados", () => {
  const { models } = agentStats(
    [
      row({ model: "opus", tasks: 2 }),
      row({ day: "2026-11-20", model: "opus", tasks: 3 }),
      row({ model: null, tasks: 4, tokens_in: 10 }),
      row({ agent: "codex", model: null, tasks: 4, failed: 1, duration_s: 5 }),
      row({ agent: "agy", model: null, tasks: 9, cancelled: 9 }),
      row({ agent: "omp", model: "x/y", tasks: 1 }),
    ],
    3,
  );
  expect(models.map((m) => [m.agent, m.model, m.tasks])).toEqual([
    ["claude_code", "opus", 5],
    ["claude_code", null, 4],
    ["codex", null, 4],
  ]);
});

test("sem uso não há linhas, e linhas sem tarefas não contam", () => {
  expect(agentStats([])).toEqual({ agents: [], models: [] });
  expect(agentStats([row({ tasks: 0 })]).agents).toEqual([]);
});

test("canceladas entram no total, mas ficam fora da taxa sem falha", () => {
  const [claude] = agentStats([
    row({ tasks: 5, failed: 1, cancelled: 1 }),
    row({ day: "2026-11-23", tasks: 1, cancelled: 1 }),
  ]).agents;
  // 6 tarefas, 2 canceladas: das 4 que contam, 1 falhou.
  expect(claude).toMatchObject({ tasks: 6, failed: 1, cancelled: 2, noFailureRate: 0.75 });
});

test("só com canceladas não há taxa para medir", () => {
  const [claude] = agentStats([row({ tasks: 2, cancelled: 2 })]).agents;
  expect(claude).toMatchObject({ tasks: 2, cancelled: 2, noFailureRate: null });
});

test("a mesma tarefa em dois modelos ou dois dias conta uma vez, e as médias são por tarefa", () => {
  const of = (model: string, day: string, failed: string[], cancelled: string[]) => row({
    model, day, tasks: 2, failed: failed.length, cancelled: cancelled.length, cost_usd: 1, duration_s: 60,
    subjects: { counted: ["a", "b"], failed, cancelled },
  });
  const rows = [of("opus", "2026-11-23", ["a"], ["b"]), of("haiku", "2026-11-23", ["a"], ["b"]), of("haiku", "2026-11-24", ["a"], ["b"])];
  const { agents, models } = agentStats(rows);
  // Uma falhou e a outra foi cancelada: das que contam, nenhuma terminou sem falhar.
  expect(agents).toMatchObject([{ tasks: 2, failed: 1, cancelled: 1, noFailureRate: 0, costUsd: 3, avgCostUsd: 1.5, avgDurationS: 90 }]);
  expect(models.map((m) => [m.model, m.tasks, m.failed, m.cancelled, m.avgCostUsd])).toEqual([["haiku", 2, 1, 1, 1], ["opus", 2, 1, 1, 0.5]]);
});
