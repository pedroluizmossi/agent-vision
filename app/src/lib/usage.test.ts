import { expect, test } from "vitest";
import type { Project, UsageRow } from "@/api";
import { NO_PROJECT, OTHER, periodDays, projectOf, summarizeUsage } from "@/lib/usage";

const projects: Project[] = [
  { id: "a", name: "app", path: "/p/app", created_at: "" },
  { id: "b", name: "lib", path: "/p/app/lib", created_at: "" },
];

const row = (day: string, cwd: string, cost: number, extra: Partial<UsageRow> = {}): UsageRow => ({
  day, agent: "claude_code", model: "opus", cwd, tasks: 1, failed: 0, cost_usd: cost, duration_s: 60, ...extra,
});

test("projeto mais específico ganha e pastas parecidas não contam", () => {
  expect(projectOf("/p/app/lib/src", projects)?.id).toBe("b");
  expect(projectOf("/p/app", projects)?.id).toBe("a");
  expect(projectOf("/p/application", projects)).toBeNull();
});

test("dias do período terminam hoje, no fuso local", () => {
  expect(periodDays(3, new Date(2026, 0, 1, 23, 0))).toEqual(["2025-12-30", "2025-12-31", "2026-01-01"]);
});

test("agrupa por projeto, ordena pelo custo e empilha por dia", () => {
  const today = new Date(2026, 10, 24);
  const rows = [
    row("2026-11-24", "/p/app", 2),
    row("2026-11-24", "/p/app/lib", 5, { failed: 1 }),
    row("2026-11-23", "/tmp/x", 1, { agent: "codex", model: null }),
    row("2026-10-01", "/p/app", 100),
  ];
  const s = summarizeUsage(rows, projects, "project", "cost", 7, today);
  expect(s.groups.map((g) => g.key)).toEqual(["a", "b", NO_PROJECT]);
  expect(s.totals).toMatchObject({ tasks: 4, failed: 1, cost: 108 });
  expect(s.days).toHaveLength(7);
  const last = s.days[6];
  expect(last.total).toBe(7);
  expect(last.parts.slice(0, 2)).toEqual([2, 5]);

  const byTasks = summarizeUsage(rows, projects, "agent", "tasks", 7, today);
  expect(byTasks.groups.map((g) => [g.key, g.tasks])).toEqual([["claude_code", 3], ["codex", 1]]);
  expect(byTasks.days[5].total).toBe(1);
});

test("a partir do sexto grupo tudo vira outros", () => {
  const rows = Array.from({ length: 7 }, (_, i) => row("2026-11-24", "/x", 10 - i, { model: `m${i}` }));
  const s = summarizeUsage(rows, [], "model", "cost", 1, new Date(2026, 10, 24));
  expect(s.groups.map((g) => g.series)).toEqual([1, 2, 3, 4, 5, 6, 6]);
  expect(s.legend.at(-1)?.key).toBe(OTHER);
  expect(s.days[0].parts[5]).toBe(5 + 4);
});
