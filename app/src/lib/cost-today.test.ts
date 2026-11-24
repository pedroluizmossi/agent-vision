import { expect, test } from "vitest";
import type { Task } from "@/api";
import { costToday } from "@/lib/cost-today";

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

test("custo zero ainda conta como gasto do dia", () => {
  const now = new Date(2026, 10, 24, 15).getTime();
  expect(costToday([t("a", at(24, 10), 0)], now)).toBe(0);
});
