import { expect, test } from "vitest";
import type { Project, Task, TaskEvent } from "@/api";
import { columnOf, columnQuery, currentActivity, groupByLabel, matchesBoard, moveCursor, periodStart, rootsWithSubtasks, toTaskFilter } from "@/lib/board";
import { taskDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const nested: Project = { id: "p2", name: "sub", path: "/home/dev/projeto/sub", created_at: "2026-11-24T00:00:00Z" };

function task(extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id: "t1",
    agent: "claude_code",
    prompt: "Corrigir o login",
    cwd: project.path,
    role: "implementador",
    model: null,
    autonomy: "full",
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

test("a coluna e a consulta são o próprio estado", () => {
  expect(columnOf(task({ status: "review", worktree: worktree("active") }))).toBe("review");
  expect(columnOf(task({ worktree: worktree("merged") }))).toBe("completed");
  expect(columnOf(task({ status: "waiting" }))).toBe("waiting");
  expect(columnOf(task({ status: "blocked" }))).toBe("blocked");
  expect(columnOf(task({ status: "failed", worktree: worktree("active") }))).toBe("failed");
  expect(columnQuery("review")).toEqual({ status: "review" });
  expect(columnQuery("completed")).toEqual({ status: "completed" });
  expect(columnQuery("running")).toEqual({ status: "running" });
});

test("o filtro do quadro segue o critério do daemon", () => {
  const projects = [project, nested];
  const now = Date.parse("2026-11-24T12:00:00Z");
  const week = { period: "week" as const };
  expect(matchesBoard(task(), { ...week, project: "p1" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ origin: "automation" }), { ...week, origin: "automation" }, projects, now)).toBe(true);
  expect(matchesBoard(task(), { ...week, origin: "user" }, projects, now)).toBe(false);
  expect(matchesBoard(task(), { ...week, origin: "unknown" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ finished_at: "2026-11-10T00:00:00Z" }), { ...week, project: "p1" }, projects, now)).toBe(false);
  expect(matchesBoard(task({ cwd: nested.path, finished_at: "2026-11-23T00:00:00Z" }), { ...week, project: "p1" }, projects, now)).toBe(false);
  expect(matchesBoard(task({ cwd: "/tmp", finished_at: "2026-11-23T00:00:00Z" }), { ...week, project: "none" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ finished_at: "2026-11-23T00:00:00Z" }), { ...week, q: "LOGIN" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ finished_at: "2026-11-23T00:00:00Z" }), { ...week, agent: "codex" }, projects, now)).toBe(false);
  // O período não esconde o que está ativo nem o que aguarda revisão.
  const old = { finished_at: "2026-01-01T00:00:00Z" };
  expect(matchesBoard(task(old), { period: "day" }, projects, now)).toBe(false);
  expect(matchesBoard(task({ ...old, worktree: { ...worktree("merged"), merged_at: "2026-11-24T10:00:00Z" } }), { period: "day" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ ...old, status: "review", worktree: worktree("active") }), { period: "day" }, projects, now)).toBe(true);
  expect(matchesBoard(task({ ...old, status: "waiting" }), { period: "day" }, projects, now)).toBe(true);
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

test("agrupar por etiqueta repete a tarefa em cada etiqueta e junta as sem etiqueta no fim", () => {
  const empty = { queued: [], running: [], waiting: [], blocked: [], review: [], completed: [], failed: [], cancelled: [] };
  const lanes = groupByLabel({
    ...empty,
    running: [task({ id: "a", labels: ["ui", "bug"] })],
    completed: [task({ id: "b", labels: ["bug"] }), task({ id: "c" }), task({ id: "d", labels: [] })],
  });
  expect(lanes.map((lane) => lane.label)).toEqual(["bug", "ui", null]);
  expect(lanes[0]!.lists).toMatchObject({ running: ["a"], completed: ["b"], queued: [] });
  expect(lanes[1]!.lists).toMatchObject({ running: ["a"], completed: [] });
  expect(lanes[2]!.lists).toMatchObject({ running: [], completed: ["c", "d"] });
  expect(groupByLabel(empty)).toEqual([]);
});

test("o cursor anda pela lista inteira, passa de grupo, pula os vazios e para nas bordas", () => {
  const sizes = [0, 3, 0, 1, 2];
  const at = (group: number, row: number) => ({ group, row });
  expect(moveCursor(sizes, null, "down")).toEqual(at(1, 0));
  expect(moveCursor(sizes, at(1, 0), "down")).toEqual(at(1, 1));
  expect(moveCursor(sizes, at(1, 2), "down")).toEqual(at(3, 0));
  expect(moveCursor(sizes, at(3, 0), "up")).toEqual(at(1, 2));
  expect(moveCursor(sizes, at(1, 0), "up")).toEqual(at(1, 0));
  expect(moveCursor(sizes, at(4, 1), "down")).toEqual(at(4, 1));
  expect(moveCursor(sizes, at(1, 2), "right")).toEqual(at(3, 0));
  expect(moveCursor(sizes, at(4, 1), "left")).toEqual(at(3, 0));
  expect(moveCursor(sizes, at(4, 1), "right")).toEqual(at(4, 1));
  expect(moveCursor([0, 0], null, "down")).toBeNull();
});

test("rootsWithSubtasks acha as raízes pelas subtarefas carregadas", () => {
  const roots = rootsWithSubtasks([
    task({ id: "raiz" }),
    task({ id: "filha", root_id: "raiz", parent_id: "raiz" }),
    task({ id: "neta", root_id: "raiz", parent_id: "filha" }),
    task({ id: "sozinha", root_id: null }),
    task({ id: "orfa", root_id: "outra" }),
  ]);
  expect([...roots].sort()).toEqual(["outra", "raiz"]);
});

test("só as principais: o filtro vai ao daemon e o WebSocket não põe subtarefa nas colunas", () => {
  const sub = task({ id: "s1", parent_id: "t1", root_id: "t1", finished_at: new Date().toISOString() });
  const mother = task({ finished_at: new Date().toISOString() });
  expect(toTaskFilter({ period: "all", roots: true }).roots).toBe(true);
  expect(toTaskFilter({ period: "all" as const }).roots).toBeUndefined();
  expect(matchesBoard(sub, { period: "all", roots: true }, [project])).toBe(false);
  expect(matchesBoard(mother, { period: "all", roots: true }, [project])).toBe(true);
  expect(matchesBoard(sub, { period: "all" as const }, [project])).toBe(true);
});

test("os chats só entram no recorte que os pede, e nunca os da ajuda", () => {
  const projects = [project, nested];
  const now = Date.parse("2026-11-24T12:00:00Z");
  const chat = task({ chat: true });
  expect(matchesBoard(chat, { period: "all" as const }, projects, now)).toBe(false);
  expect(matchesBoard(chat, { period: "all" as const, chats: true }, projects, now)).toBe(true);
  expect(matchesBoard({ ...chat, chat_kind: "help" }, { period: "all" as const, chats: true }, projects, now)).toBe(false);
  expect(toTaskFilter({ period: "all" as const, chats: true })).toMatchObject({ chat: "all", chat_kind: "panel" });
  expect(toTaskFilter({ period: "all" as const })).not.toHaveProperty("chat");
});

test("a busca também casa com o título que o usuário deu à tarefa, como no daemon", () => {
  const titled = task({ title: "Autenticação nova", prompt: "Corrigir o login" });
  expect(matchesBoard(titled, { period: "all", q: "autenticação" }, [project])).toBe(true);
});
