import { expect, test } from "vitest";
import type { Project, Task, TaskEvent } from "@/api";
import { columnOf, columnQuery, currentActivity, dropAction, matchesBoard, periodStart } from "@/lib/board";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const nested: Project = { id: "p2", name: "sub", path: "/home/dev/projeto/sub", created_at: "2026-11-24T00:00:00Z" };

function task(extra: Partial<Task> = {}): Task {
  return {
    id: "t1",
    agent: "claude_code",
    prompt: "Corrigir o login",
    cwd: project.path,
    role: "implementador",
    model: null,
    autonomy: "edit",
    status: "completed",
    created_at: "2026-11-20T10:00:00Z",
    started_at: "2026-11-20T10:00:00Z",
    finished_at: "2026-11-20T10:05:00Z",
    exit_code: 0,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const worktree = (state: "active" | "merged" | "discarded") => ({
  repo: project.path,
  name: "av-1",
  path: "/wt/av-1",
  dir: "/wt/av-1",
  branch: "av/av-1",
  base: "abc",
  commit: null,
  state,
});

test("concluída com worktree aberta vai para Em revisão; mesclada volta para Concluída", () => {
  expect(columnOf(task({ worktree: worktree("active") }))).toBe("review");
  expect(columnOf(task({ worktree: worktree("merged") }))).toBe("completed");
  expect(columnOf(task({ status: "failed", worktree: worktree("active") }))).toBe("failed");
  expect(columnQuery("review")).toEqual({ status: "completed", review: true });
  expect(columnQuery("completed")).toEqual({ status: "completed", review: false });
  expect(columnQuery("running")).toEqual({ status: "running" });
});

test("soltar só pede cancelar o que está ativo, reenviar o que parou e mesclar o que está em revisão", () => {
  expect(dropAction("running", "cancelled")).toBe("cancel");
  expect(dropAction("queued", "cancelled")).toBe("cancel");
  expect(dropAction("failed", "queued")).toBe("retry");
  expect(dropAction("review", "queued")).toBe("retry");
  expect(dropAction("review", "completed")).toBe("merge");
  expect(dropAction("running", "completed")).toBeNull();
  expect(dropAction("completed", "review")).toBeNull();
  expect(dropAction("review", "cancelled")).toBeNull();
  expect(dropAction("running", "queued")).toBeNull();
});

test("o filtro do quadro segue o critério do daemon", () => {
  const projects = [project, nested];
  const now = Date.parse("2026-11-24T12:00:00Z");
  const week = { period: "week" as const };
  expect(matchesBoard(task(), { ...week, project: "p1" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ finished_at: "2026-11-10T00:00:00Z" }), { ...week, project: "p1" }, projects, now)).toBe(false);
  expect(matchesBoard(task({ cwd: nested.path, finished_at: "2026-11-23T00:00:00Z" }), { ...week, project: "p1" }, projects, now)).toBe(false);
  expect(matchesBoard(task({ cwd: "/tmp", finished_at: "2026-11-23T00:00:00Z" }), { ...week, project: "none" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ finished_at: "2026-11-23T00:00:00Z" }), { ...week, q: "LOGIN" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ finished_at: "2026-11-23T00:00:00Z" }), { ...week, agent: "codex" }, projects, now)).toBe(false);
  // O período não esconde o que está ativo nem o que aguarda revisão.
  const old = { finished_at: "2026-01-01T00:00:00Z" };
  expect(matchesBoard(task(old), { period: "day" }, projects, now)).toBe(false);
  expect(matchesBoard(task({ ...old, worktree: worktree("active") }), { period: "day" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ status: "running", finished_at: null }), { period: "day" }, projects, now)).toBe(true);
  expect(periodStart("all")).toBeUndefined();
});

function event(seq: number, kind: Record<string, unknown>): TaskEvent {
  return { task_id: "t1", seq, ts: "2026-11-24T00:00:00Z", ...kind } as unknown as TaskEvent;
}

test("a atividade é a ferramenta em uso ou o começo da última mensagem", () => {
  const start = event(1, { type: "user_message", text: "faça" });
  expect(currentActivity([start])).toBeNull();
  const tool = event(2, { type: "tool_call", id: "a", name: "Bash", input: { command: "pnpm test\n--watch" } });
  expect(currentActivity([start, tool])).toEqual({ kind: "tool", text: "Bash · pnpm test" });
  const result = event(3, { type: "tool_result", id: "a", output: "ok", is_error: false });
  expect(currentActivity([start, tool, result])).toEqual({ kind: "tool", text: "Bash · pnpm test" });
  const message = event(4, { type: "message", text: "\nTodos os testes passaram.\nResumo:" });
  expect(currentActivity([start, tool, result, message])).toEqual({ kind: "message", text: "Todos os testes passaram." });
});
