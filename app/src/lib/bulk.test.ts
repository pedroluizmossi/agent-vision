import { expect, test } from "vitest";
import type { Task, TaskWorktree } from "@/api";
import { bulkApplies, bulkSummary, bulkTargets, pruneSelection, rangeIds, runBulk } from "./bulk";
import { taskDefaults } from "@/test/fixtures";

function task(id: string, status: Task["status"], extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id,
    agent: "claude_code",
    prompt: id,
    cwd: "/p",
    role: null,
    model: null,
    autonomy: "read_only",
    status,
    created_at: "",
    started_at: null,
    finished_at: null,
    exit_code: null,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const worktree = (state: TaskWorktree["state"]): TaskWorktree => ({
  repo: "/p",
  name: "w",
  path: "/w",
  dir: "/w",
  branch: "av/w",
  base: "abc",
  commit: null,
  state,
});

const queued = task("q", "queued");
const running = task("r", "running");
const failed = task("f", "failed");
const cancelled = task("c", "cancelled");
const done = task("d", "completed");
const review = task("v", "review", { worktree: worktree("active") });
const merged = task("m", "completed", { worktree: worktree("merged") });
const waiting = task("w", "waiting");
const all = [queued, running, waiting, failed, cancelled, done, review, merged];

test("cada ação em massa só vale para as tarefas certas", () => {
  const ids = (action: Parameters<typeof bulkTargets>[0]) => bulkTargets(action, all).map((t) => t.id);
  expect(ids("cancel")).toEqual(["q", "r", "w"]);
  expect(ids("retry")).toEqual(["f", "c", "d", "v", "m"]);
  expect(ids("delete")).toEqual(["w", "f", "c", "d", "v", "m"]);
  expect(ids("merge")).toEqual(["v"]);
  expect(bulkApplies("merge", merged)).toBe(false);
});

test("o intervalo do Shift+clique segue a ordem da coluna nos dois sentidos", () => {
  const column = ["a", "b", "c", "d", "e"];
  expect(rangeIds(column, "b", "d")).toEqual(["b", "c", "d"]);
  expect(rangeIds(column, "e", "c")).toEqual(["c", "d", "e"]);
  expect(rangeIds(column, null, "c")).toEqual(["c"]);
  // Âncora em outra coluna não vira intervalo.
  expect(rangeIds(column, "x", "c")).toEqual(["c"]);
});

test("a seleção perde os ids que sumiram do quadro e fica igual se nada sumiu", () => {
  const selected = new Set(["a", "b"]);
  expect(pruneSelection(selected, new Set(["a", "b", "c"]))).toBe(selected);
  expect([...pruneSelection(selected, new Set(["b"]))]).toEqual(["b"]);
});

test("rodar em massa continua depois de uma falha e respeita a concorrência", async () => {
  let running = 0;
  let peak = 0;
  const result = await runBulk(
    [failed, cancelled, done, review, merged],
    async (t) => {
      running++;
      peak = Math.max(peak, running);
      await new Promise((resolve) => setTimeout(resolve, 1));
      running--;
      if (t.id === "c") throw new Error("não deu");
    },
    2,
  );
  expect(peak).toBe(2);
  expect(result.done.map((t) => t.id).sort()).toEqual(["d", "f", "m", "v"]);
  expect(result.failed).toEqual([{ task: cancelled, error: new Error("não deu") }]);
});

test("o resumo junta acertos e falhas, e omite os acertos quando todas falharam", () => {
  const error = new Error("x");
  expect(bulkSummary("retry", { done: [failed, done, cancelled], failed: [{ task: review, error }] })).toEqual([
    { key: "board.bulk.done.retry", count: 3 },
    { key: "board.bulk.failed", count: 1 },
  ]);
  expect(bulkSummary("delete", { done: [], failed: [{ task: review, error }] })).toEqual([
    { key: "board.bulk.failed", count: 1 },
  ]);
  expect(bulkSummary("merge", { done: [], failed: [] })).toEqual([{ key: "board.bulk.done.merge", count: 0 }]);
});

test("só tarefas paradas com sessão e worktree aberta aceitam mensagem", async () => {
  const { canMessage } = await import("@/lib/bulk");
  const base = { status: "completed", session_id: "s", worktree: null } as unknown as Parameters<typeof canMessage>[0];
  expect(canMessage(base)).toBe(true);
  expect(canMessage({ ...base, session_id: null })).toBe(false);
  expect(canMessage({ ...base, status: "cancelled", session_id: null })).toBe(true);
  expect(canMessage({ ...base, status: "failed", session_id: null })).toBe(true);
  expect(canMessage({ ...base, status: "waiting" })).toBe(true);
  expect(canMessage({ ...base, status: "running" })).toBe(false);
  expect(canMessage({ ...base, worktree: { state: "merged" } } as never)).toBe(false);
});
