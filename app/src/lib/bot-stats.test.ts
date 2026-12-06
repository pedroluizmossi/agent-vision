import { expect, test } from "vitest";
import type { Task } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { botStats, runOrigin } from "./bot-stats";

const run = (over: Partial<Task>): Task => ({ ...taskDefaults, id: crypto.randomUUID(), ...over }) as Task;

test("a origem de cada execução", () => {
  expect(runOrigin(run({ parent_id: "p", meta: { "bot.source": "manual" } }))).toBe("conversation");
  expect(runOrigin(run({ meta: { "bot.source": "manual", "bot.terminal": "s1" } }))).toBe("terminal");
  expect(runOrigin(run({ meta: { "bot.source": "schedule", "schedule.id": "x" } }))).toBe("schedule");
  expect(runOrigin(run({ meta: { "bot.source": "pull_opened" } }))).toBe("event");
  expect(runOrigin(run({ meta: { "bot.source": "manual" } }))).toBe("direct");
});

test("taxa de sucesso só das que terminaram e custo médio só das com custo", () => {
  const stats = botStats([
    run({ status: "completed", cost_usd: 1 }),
    run({ status: "review", cost_usd: 3 }),
    run({ status: "failed", cost_usd: null }),
    run({ status: "running", cost_usd: null, parent_id: "p" }),
  ]);
  expect(stats).toMatchObject({ runs: 4, settled: 3, averageCost: 2 });
  expect(stats.successRate).toBeCloseTo(2 / 3);
  expect(stats.origins.conversation).toBe(1);
  expect(botStats([])).toMatchObject({ runs: 0, successRate: null, averageCost: null });
});
