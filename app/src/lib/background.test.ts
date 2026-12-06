import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { runningBackground } from "./background";

const list = (seq: number, ts: string, ids: string[]): TaskEvent => ({
  task_id: "t",
  seq,
  ts,
  type: "background_tasks",
  tasks: ids.map((id) => ({ task_id: id, kind: "local_bash", description: `cmd ${id}` })),
});

test("a lista do último evento, com a hora em que cada comando entrou", () => {
  const events = [
    list(1, "2026-12-05T10:00:00Z", ["a"]),
    { task_id: "t", seq: 2, ts: "2026-12-05T10:01:00Z", type: "message", text: "oi" } as TaskEvent,
    list(3, "2026-12-05T10:02:00Z", ["a", "b"]),
  ];
  expect(runningBackground({ status: "running" }, events)).toEqual([
    { task_id: "a", kind: "local_bash", description: "cmd a", since: "2026-12-05T10:00:00Z" },
    { task_id: "b", kind: "local_bash", description: "cmd b", since: "2026-12-05T10:02:00Z" },
  ]);
});

test("um comando que saiu e voltou conta do novo começo; lista vazia não mostra nada", () => {
  const events = [list(1, "2026-12-05T10:00:00Z", ["a"]), list(2, "2026-12-05T10:01:00Z", []), list(3, "2026-12-05T10:05:00Z", ["a"])];
  expect(runningBackground({ status: "running" }, events)[0]?.since).toBe("2026-12-05T10:05:00Z");
  expect(runningBackground({ status: "running" }, events.slice(0, 2))).toEqual([]);
});

test("tarefa assentada não tem nada em segundo plano, mesmo sem o evento vazio", () => {
  expect(runningBackground({ status: "completed" }, [list(1, "2026-12-05T10:00:00Z", ["a"])])).toEqual([]);
  expect(runningBackground({ status: "running" }, undefined)).toEqual([]);
});
