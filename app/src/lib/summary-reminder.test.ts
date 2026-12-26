import { expect, test } from "vitest";
import type { Task } from "@/api";
import i18n from "@/lib/i18n";
import { summaryDue, summaryLine } from "@/lib/summary-reminder";

test("o resumo sai depois do horário e uma vez por dia", () => {
  const evening = new Date(2026, 10, 24, 18, 5);
  expect(summaryDue(evening, "18:00", null)).toBe(true);
  expect(summaryDue(evening, "18:00", "2026-11-24")).toBe(false);
  expect(summaryDue(evening, "18:00", "2026-11-23")).toBe(true);
  expect(summaryDue(new Date(2026, 10, 24, 17, 59), "18:00", null)).toBe(false);
});

test("a linha do resumo conta só as tarefas de hoje do usuário", async () => {
  await i18n.changeLanguage("pt-BR");
  const now = new Date(2026, 10, 24, 18, 0);
  const task = (status: string, created: Date, parent: string | null = null, cost = 1) =>
    ({ id: Math.random().toString(), status, created_at: created.toISOString(), parent_id: parent, cost_usd: cost }) as unknown as Task;
  const today = new Date(2026, 10, 24, 10, 0);
  const tasks = [task("completed", today), task("failed", today), task("completed", today, "pai"), task("completed", new Date(2026, 10, 23, 10, 0))];
  expect(summaryLine(tasks, now)).toEqual(expect.stringMatching(/^2 tarefas, 1 concluídas, 1 com falha, US\$\s2,00\.$/));
  expect(summaryLine([], now)).toBeNull();
  expect(summaryLine([task("completed", today), { ...task("completed", today), chat: true }], now)).toMatch(/^2 tarefas, .*\. Inclui 1 chat\.$/);
});
