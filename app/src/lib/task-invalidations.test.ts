import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { removeTask } from "./daemon/task-sync";
import { keys, upsertTask } from "./daemon";
import { taskDefaults } from "@/test/fixtures";

const task = { ...taskDefaults, id: "a", status: "completed", agent: "codex", prompt: "p", cwd: "/p" } as Task;

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test("editar o título troca a linha sem reler contagens, Git, uso ou início", () => {
  vi.useFakeTimers();
  const qc = new QueryClient();
  qc.setQueryData(keys.task(task.id), task);
  qc.setQueryData(keys.dashboard, [task]);
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  upsertTask(qc, { ...task, title: "Novo" });
  expect(qc.getQueryData<Task[]>(keys.dashboard)?.[0].title).toBe("Novo");
  vi.advanceTimersByTime(200);
  for (const queryKey of [keys.dashboard, keys.counts, ["git"], ["usage"], keys.worktreeChecks]) {
    expect(invalidate).not.toHaveBeenCalledWith({ queryKey });
  }
  qc.clear();
});

test("dois fins de turno chegam imediatamente e agrupam consultas de totais", () => {
  vi.useFakeTimers();
  const qc = new QueryClient();
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  for (const id of ["a", "b"]) {
    qc.setQueryData(keys.task(id), { ...task, id, status: "running" });
    upsertTask(qc, { ...task, id });
    expect(qc.getQueryData<Task>(keys.task(id))?.status).toBe("completed");
  }
  vi.advanceTimersByTime(200);
  const calls = invalidate.mock.calls.map(([filter]) => filter?.queryKey?.[0]);
  for (const name of [keys.counts[0], "git", "usage", "board-counts"]) {
    expect(calls.filter((key) => key === name)).toHaveLength(1);
  }
  qc.clear();
});

test("atualiza e remove a tarefa nos espaços em cache sem repetir a paginação", () => {
  vi.useFakeTimers();
  const qc = new QueryClient();
  const lista = ["scoped", "tasks", "workspace:loja"];
  const outra = ["scoped", "tasks", "workspace:admin"];
  const busca = ["scoped", "search", "workspace:loja", "p"];
  const chats = ["scoped", "chats", "workspace:loja"];
  qc.setQueryData(keys.task(task.id), task);
  qc.setQueryData(lista, { pages: [{ tasks: [task] }] });
  qc.setQueryData(outra, { pages: [{ tasks: [] }] });
  qc.setQueryData(busca, [{ task, hits: [] }]);
  qc.setQueryData(chats, [task]);
  const updated = { ...task, title: "Novo" };
  upsertTask(qc, updated);
  vi.advanceTimersByTime(200);
  expect(qc.getQueryState(lista)?.isInvalidated).toBe(false);
  expect(qc.getQueryData(lista)).toEqual({ pages: [{ tasks: [updated] }] });
  expect(qc.getQueryData(outra)).toEqual({ pages: [{ tasks: [] }] });
  removeTask(qc, task.id);
  expect(qc.getQueryData(lista)).toEqual({ pages: [{ tasks: [] }] });
  expect(qc.getQueryData(busca)).toEqual([]);
  expect(qc.getQueryData(chats)).toEqual([]);
  qc.clear();
});

test("o merge atualiza o bloqueio do quadro mesmo sem mudar o estado da execução", () => {
  vi.useFakeTimers();
  const qc = new QueryClient();
  const worktree = { repo: "/p", path: "/w", dir: "/w", name: "w", branch: "av/w", base: "a", commit: null };
  qc.setQueryData(keys.task(task.id), { ...task, worktree: { ...worktree, state: "active" } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  upsertTask(qc, { ...task, worktree: { ...worktree, state: "merged", commit: "b" } });
  expect(invalidate).toHaveBeenCalledWith({ queryKey: ["planned-work"] });
  vi.advanceTimersByTime(200);
  qc.clear();
});
