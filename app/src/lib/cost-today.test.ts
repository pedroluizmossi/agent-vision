import { expect, test } from "vitest";
import type { Task, UsageRow } from "@/api";
import { costToday, sessionCostToday } from "@/lib/cost-today";

const base = { agent: "codex", cwd: "/p", prompt: "x", autonomy: "edit", status: "completed", started_at: null, finished_at: null, exit_code: 0, session_id: null, summary: null, retry_of: null, turns: 1 } as const;
// Horários montados no fuso local, como o app compara.
const at = (day: number, hour: number, minute = 0) => new Date(2026, 10, day, hour, minute).toISOString();
const t = (id: string, created_at: string, cost_usd: number | null): Task => ({ ...base, id, created_at, cost_usd }) as Task;

test("soma só o custo das tarefas criadas hoje, no fuso local", () => {
  const now = new Date(2026, 10, 24, 15).getTime();
  const tasks = [
    t("a", at(24, 0, 0), 0.5),
    t("b", at(24, 14), 0.73),
    t("c", at(24, 9), null),
    t("d", at(23, 23, 59), 4),
    t("e", at(25, 0, 0), 2),
  ];
  expect(costToday(tasks, now)).toBeCloseTo(1.23);
});

test("sem custo hoje não há valor para mostrar", () => {
  const now = new Date(2026, 10, 24, 15).getTime();
  expect(costToday([], now)).toBeNull();
  expect(costToday([t("a", at(24, 10), null), t("b", at(20, 10), 3)], now)).toBeNull();
  expect(costToday([t("a", "inválida", 1)], now)).toBeNull();
});

test("sessões de hoje somam pelo custo mostrado e contam quantas entraram", () => {
  const now = new Date(2026, 10, 24, 15).getTime();
  const row = (day: string, tasks: number, cost_usd: number, api_equivalent_usd: number): UsageRow => ({
    day, agent: "claude_code", model: "opus", cwd: "/p", tasks, failed: 0, cost_usd, duration_s: 0,
    tokens_in: 0, tokens_out: 0, api_equivalent_usd, estimated_usd: 0, source: "session", unpriced_tokens: 0,
  });
  const rows = [row("2026-11-24", 3, 0, 12), row("2026-11-24", 1, 0.5, 0), row("2026-11-23", 9, 0, 99), row("2026-11-24", 2, 0, 0)];
  expect(sessionCostToday(rows, now)).toEqual({ total: 12.5, count: 4 });
  // Só o gasto real: a assinatura fica de fora.
  expect(sessionCostToday(rows, now, "spent")).toEqual({ total: 0.5, count: 1 });
  expect(sessionCostToday([], now)).toEqual({ total: null, count: 0 });
});

test("o custo de hoje das tarefas segue o custo mostrado", () => {
  const now = new Date(2026, 10, 24, 15).getTime();
  const plan = { ...t("p", at(24, 10), null), api_equivalent_usd: 2 } as Task;
  expect(costToday([plan], now)).toBe(2);
  expect(costToday([plan], now, "spent")).toBeNull();
});

test("custo zero ainda conta como gasto do dia", () => {
  const now = new Date(2026, 10, 24, 15).getTime();
  expect(costToday([t("a", at(24, 10), 0)], now)).toBe(0);
});
