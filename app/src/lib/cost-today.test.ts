import { expect, test } from "vitest";
import type { UsageRow } from "@/api";
import { usageCostToday } from "@/lib/cost-today";
import { usageRowDefaults } from "@/test/fixtures";

const now = new Date(2026, 10, 24, 15).getTime();
const row = (day: string, tasks: number, cost_usd: number, api_equivalent_usd = 0, source: UsageRow["source"] = "task"): UsageRow => ({
  ...usageRowDefaults, day, agent: "claude_code", model: "opus", cwd: "/p", tasks, failed: 0, cost_usd, duration_s: 0,
  api_equivalent_usd, source,
});

test("sessões de hoje somam pelo custo mostrado e contam quantas entraram", () => {
  const rows = [row("2026-11-24", 3, 0, 12, "session"), row("2026-11-24", 1, 0.5, 0, "session"), row("2026-11-23", 9, 0, 99, "session"), row("2026-11-24", 2, 0, 0, "session")];
  expect(usageCostToday(rows, now)).toEqual({ total: 12.5, count: 4 });
  // Só o gasto real: a assinatura fica de fora.
  expect(usageCostToday(rows, now, "spent")).toEqual({ total: 0.5, count: 1 });
  expect(usageCostToday([], now)).toEqual({ total: null, count: 0 });
});

test("tarefas entram pelo dia do consumo, não pelo dia em que foram criadas", () => {
  // O daemon agrega pelo momento de cada turno (`usage_observations.at`): uma tarefa criada ontem e
  // retomada hoje tem uma linha de hoje com o que gastou hoje; o que uma tarefa de hoje gastou ontem
  // (ou o turno de ontem de qualquer outra) fica na linha de ontem.
  const rows = [row("2026-11-23", 1, 4), row("2026-11-24", 1, 0.25), row("2026-11-24", 2, 0.5, 1), row("2026-11-25", 1, 2)];
  expect(usageCostToday(rows, now)).toEqual({ total: 1.75, count: 3 });
  expect(usageCostToday(rows, now, "spent")).toEqual({ total: 0.75, count: 3 });
});

test("o dia segue o fuso local, como a chave que o daemon devolve com tz_offset", () => {
  const rows = [row("2026-11-24", 1, 1), row("2026-11-23", 1, 3)];
  expect(usageCostToday(rows, new Date(2026, 10, 24, 0, 0).getTime()).total).toBe(1);
  expect(usageCostToday(rows, new Date(2026, 10, 23, 23, 59).getTime()).total).toBe(3);
});

test("linha de hoje sem custo (modelo sem preço, tentativa sem uso) não aparece nem conta", () => {
  expect(usageCostToday([row("2026-11-24", 5, 0)], now)).toEqual({ total: null, count: 0 });
});

test("a tarefa que usou dois modelos hoje conta uma vez", () => {
  const of = (model: string, ...counted: string[]): UsageRow =>
    ({ ...row("2026-11-24", counted.length, 1), model, subjects: { counted, failed: [], cancelled: [] } });
  expect(usageCostToday([of("opus", "a"), of("haiku", "a", "b")], now)).toEqual({ total: 2, count: 2 });
});
