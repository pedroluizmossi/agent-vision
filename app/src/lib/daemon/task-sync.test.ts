import { QueryClient } from "@tanstack/react-query";
import { expect, test } from "vitest";
import type { Task } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { keys } from "./cache";
import { upsertTask } from "./task-sync";

const chat = (over: Partial<Task> = {}) => ({
  ...taskDefaults, id: "c1", chat: true, cwd: "/a", status: "running", prompt: "oi", ...over,
}) as Task;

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
