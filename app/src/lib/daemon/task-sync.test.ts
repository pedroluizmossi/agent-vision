import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { WITH_CHATS } from "@/lib/chats";
import { keys, type TaskPages } from "./cache";
import { upsertTask } from "./task-sync";

const chat = (over: Partial<Task> = {}) => ({
  ...taskDefaults, id: "c1", chat: true, cwd: "/a", status: "running", prompt: "oi", ...over,
}) as Task;

afterEach(() => vi.useRealTimers());

function client() {
  const qc = new QueryClient();
  qc.setQueryData<Task[]>(keys.projectChats("a"), []);
  qc.setQueryData<Task[]>(keys.projectChats("b"), []);
  const stale = (id: string) => qc.getQueryState(keys.projectChats(id))!.isInvalidated;
  return { qc, stale };
}

test("a conversa nova faz as listas dos projetos relerem, e os eventos seguintes dela não", () => {
  const { qc, stale } = client();
  upsertTask(qc, chat());
  expect([stale("a"), stale("b")]).toEqual([true, true]);

  // O daemon respondeu: ela é do projeto `a`.
  qc.setQueryData<Task[]>(keys.projectChats("a"), [chat()]);
  qc.setQueryData<Task[]>(keys.projectChats("b"), []);
  upsertTask(qc, chat({ turns: 2 }));
  expect([stale("a"), stale("b")]).toEqual([false, false]);
  expect(qc.getQueryData<Task[]>(keys.projectChats("a"))![0]!.turns).toBe(2);
});

test("a conversa que muda de pasta faz a lista reler", () => {
  const { qc, stale } = client();
  qc.setQueryData(keys.task("c1"), chat());
  upsertTask(qc, chat({ cwd: "/b" }));
  expect(stale("b")).toBe(true);
});

test("as subtarefas do quadro seguem o recorte de cada lista", () => {
  const { qc } = client();
  const [only, both] = [[...keys.boardSubtasks, false], [...keys.boardSubtasks, true]];
  for (const key of [only, both]) qc.setQueryData<Task[]>(key, []);
  const ids = (key: unknown[]) => qc.getQueryData<Task[]>(key)!.map((t) => t.id);

  upsertTask(qc, chat({ id: "de-tarefa", chat: false, parent_id: "t1" }));
  upsertTask(qc, chat({ id: "de-chat", parent_id: "c1" }));
  upsertTask(qc, chat({ id: "da-ajuda", chat_kind: "help", parent_id: "h1" }));
  expect(ids(only)).toEqual(["de-tarefa"]);
  expect(ids(both)).toEqual(["de-chat", "de-tarefa"]);
});

test("a tabela de tarefas sem chats só relê quando ganha uma linha: a do chat que virou tarefa", () => {
  vi.useFakeTimers();
  const { qc } = client();
  const [only, both] = [[...keys.allTasks, {}], [...keys.allTasks, WITH_CHATS]];
  const empty: TaskPages = { pages: [{ tasks: [], more: false }], pageParams: [undefined] };
  for (const key of [only, both]) qc.setQueryData(key, empty);
  const stale = () => {
    vi.advanceTimersByTime(200);
    return [only, both].map((key) => qc.getQueryState(key)!.isInvalidated);
  };

  upsertTask(qc, chat());
  expect(stale()).toEqual([false, true]);

  qc.setQueryData(both, { ...empty, pages: [{ tasks: [chat()], more: false }] });
  upsertTask(qc, chat({ chat: false }));
  expect(stale()[0]).toBe(true);
  expect(qc.getQueryData<TaskPages>(both)!.pages[0]!.tasks[0]!.chat).toBe(false);
});

test("a tarefa que termina faz o uso e os blocos do histórico de uso relerem juntos", async () => {
  vi.useFakeTimers();
  const { qc } = client();
  const uses = [["usage", 365, "tasks"], ["usage-history", "all", "2026-12-01"]];
  for (const key of uses) qc.setQueryData(key, []);
  qc.setQueryData(keys.task("c1"), chat());
  upsertTask(qc, chat({ status: "completed", finished_at: "2026-12-20T12:00:00Z" }));
  await vi.advanceTimersByTimeAsync(5_000);
  expect(uses.map((key) => qc.getQueryState(key)!.isInvalidated)).toEqual([true, true]);
});
