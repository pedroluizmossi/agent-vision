import { expect, test } from "vitest";
import type { SessionStats, Task } from "@/api";
import { costliest, periodStart } from "@/lib/usage-top";

const now = new Date(2026, 10, 24, 15, 0);

const task = (id: string, cost: number | null, api: number | null = null) =>
  ({ id, agent: "codex", prompt: id, cost_usd: cost, api_equivalent_usd: api }) as Task;

const session = (id: string, cost: number | null, api: number | null, lastAt: string | null): SessionStats => ({
  agent: "claude_code", id, models: [], tokens: { input: 0, output: 0 }, cost_usd: cost, cost_estimated: true,
  api_equivalent_usd: api, plan: null, messages: 0, tool_calls: 0, tool_errors: 0, first_at: lastAt, last_at: lastAt,
});

test("o período começa na meia-noite local do primeiro dia", () => {
  expect(periodStart(7, now)).toBe(new Date(2026, 10, 18).getTime());
});

test("junta tarefas e sessões do período pelo gasto mais o equivalente em API", () => {
  const list = costliest(
    [task("t1", 1), task("t2", 0, 4), task("t3", 0)],
    [
      session("s1", null, 9, new Date(2026, 10, 20).toISOString()),
      session("s2", 2, null, new Date(2026, 10, 24, 9).toISOString()),
      // Última atividade antes do período: fica de fora.
      session("s3", 50, null, new Date(2026, 10, 10).toISOString()),
      session("s4", 50, null, null),
    ],
    7, now, 4,
  );
  expect(list.map((i) => (i.kind === "task" ? i.task.id : i.stats.id))).toEqual(["s1", "t2", "s2", "t1"]);
  expect(list[2]).toMatchObject({ kind: "session", spent: 2, estimated: true });
});
