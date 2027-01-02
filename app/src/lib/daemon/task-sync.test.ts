import { QueryClient, QueryObserver } from "@tanstack/react-query";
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

test("o turno que termina relê o contexto mais uma vez, para a composição que a CLI demorou a dizer", async () => {
  vi.useFakeTimers();
  const { qc } = client();
  const reads: string[] = [];
  const open = (...key: string[]) => new QueryObserver(qc, {
    queryKey: ["usage-context", ...key], queryFn: () => { reads.push(key.join(" ")); return []; }, staleTime: Infinity, initialData: [],
  }).subscribe(() => {});
  const close = open("turns", "c1");
  open("turns", "c2");
  open("tasks");
  qc.setQueryData(keys.task("c1"), chat());
  upsertTask(qc, chat({ status: "completed", finished_at: "2026-12-20T12:00:00Z" }));
  await vi.advanceTimersByTimeAsync(500);
  expect(reads.sort()).toEqual(["tasks", "turns c1", "turns c2"]);
  // Passado o prazo da CLI, só a tarefa que terminou, e uma vez.
  await vi.advanceTimersByTimeAsync(10_000);
  expect(reads.slice(3)).toEqual(["turns c1"]);

  // Com o detalhe fechado, nada é buscado para ele.
  close();
  upsertTask(qc, chat({ status: "completed", turns: 2, finished_at: "2026-12-20T13:00:00Z" }));
  await vi.advanceTimersByTimeAsync(10_000);
  expect(reads.slice(4).sort()).toEqual(["tasks", "turns c2"]);
});

test("o contexto da conversa aberta relê uma vez quando o turno dela acaba, e não a cada mudança nem pelo turno de outra", async () => {
  vi.useFakeTimers();
  const { qc } = client();
  let reads = 0;
  const close = new QueryObserver(qc, {
    queryKey: keys.conversationContext("c1"), queryFn: () => { reads += 1; return []; }, staleTime: Infinity, initialData: [],
  }).subscribe(() => {});
  for (const id of ["c1", "c2"]) qc.setQueryData(keys.task(id), chat({ id }));
  upsertTask(qc, chat({ id: "c1", cost_usd: 1, context: { used: 10 } }));
  upsertTask(qc, chat({ id: "c1", cost_usd: 2, context: { used: 20 } }));
  upsertTask(qc, chat({ id: "c2", status: "completed", finished_at: "2026-12-20T12:00:00Z" }));
  await vi.advanceTimersByTimeAsync(5_000);
  expect(reads).toBe(0);
  upsertTask(qc, chat({ id: "c1", status: "completed", finished_at: "2026-12-20T12:00:00Z" }));
  await vi.advanceTimersByTimeAsync(5_000);
  expect(reads).toBe(1);
  close();
  upsertTask(qc, chat({ id: "c1", status: "completed", turns: 2, finished_at: "2026-12-20T13:00:00Z" }));
  await vi.advanceTimersByTimeAsync(5_000);
  expect(reads).toBe(1);
});

test("a tarefa desvinculada ou levada a outro item sai da lista do item antigo", () => {
  const { qc } = client();
  const key = keys.sourceTasks("a", "github", ["12", "13"]);
  const source = (id: string) => ({ provider: "github" as const, id, url: `https://github.com/a/b/issues/${id}`, title: `item ${id}` });
  const linked = (over: Partial<Task>) => chat({ id: "t1", chat: false, source: source("12"), ...over });
  const listed = () => qc.getQueryData<Task[]>(key)!.map((t) => [t.id, t.source?.id]);

  qc.setQueryData<Task[]>(key, [linked({})]);
  upsertTask(qc, linked({ source: null }));
  expect(listed()).toEqual([]);

  qc.setQueryData<Task[]>(key, [linked({})]);
  upsertTask(qc, linked({ source: source("99") }));
  expect(listed()).toEqual([]);

  // Ainda num item da lista: só troca.
  qc.setQueryData<Task[]>(key, [linked({})]);
  upsertTask(qc, linked({ source: source("13") }));
  expect(listed()).toEqual([["t1", "13"]]);
});
