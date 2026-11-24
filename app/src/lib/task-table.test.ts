import { expect, test } from "vitest";
import type { Task } from "@/api";
import { sortTasks } from "@/lib/task-table";

const t = (id: string, extra: Partial<Task>): Task => ({
  id, agent: "codex", prompt: id, cwd: "/p", autonomy: "edit", status: "completed", created_at: "2026-11-24T00:00:00Z",
  started_at: null, finished_at: null, exit_code: 0, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
}) as Task;

test("ordena por custo e duração com os vazios no fim", () => {
  const tasks = [
    t("a", { cost_usd: 1 }),
    t("b", { cost_usd: null }),
    t("c", { cost_usd: 3, started_at: "2026-11-24T00:00:00Z", finished_at: "2026-11-24T00:01:00Z" }),
  ];
  expect(sortTasks(tasks, { key: "cost", dir: "desc" }, 0).map((x) => x.id)).toEqual(["c", "a", "b"]);
  expect(sortTasks(tasks, { key: "cost", dir: "asc" }, 0).map((x) => x.id)).toEqual(["a", "c", "b"]);
  expect(sortTasks(tasks, { key: "duration", dir: "desc" }, 0)[0].id).toBe("c");
});

test("filtra por texto e período", async () => {
  const { filterTasks } = await import("@/lib/task-table");
  const now = new Date(2026, 10, 24, 12);
  const tasks = [
    t("abc", { prompt: "Corrigir o LOGIN", created_at: new Date(2026, 10, 24, 9).toISOString() }),
    t("def", { prompt: "outra", role: "revisor", created_at: new Date(2026, 10, 20).toISOString() }),
  ];
  expect(filterTasks(tasks, "login", "all", now).map((x) => x.id)).toEqual(["abc"]);
  expect(filterTasks(tasks, "revisor", "week", now).map((x) => x.id)).toEqual(["def"]);
  expect(filterTasks(tasks, "", "today", now).map((x) => x.id)).toEqual(["abc"]);
  expect(filterTasks(tasks, "de", "all", now).map((x) => x.id)).toEqual(["def"]);
});
