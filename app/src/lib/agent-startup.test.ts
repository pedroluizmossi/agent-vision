import { expect, test } from "vitest";
import type { Task, TaskEvent } from "@/api";
import { agentStartup } from "./agent-startup";

const task = { status: "running", turns: 1 } as Task;
const request: TaskEvent = { task_id: "a", seq: 1, type: "user_message", text: "oi", ts: new Date(0).toISOString() };

test("ignora fila, turnos seguintes, resposta parcial e espera por permissão", () => {
  expect(agentStartup(task, [], false)).toBeNull();
  expect(agentStartup({ ...task, turns: 2 }, [request], false)).toBeNull();
  expect(agentStartup(task, [request], true)).toBeNull();
  expect(agentStartup({ ...task, waiting: "permission" }, [request], false)).toBeNull();
});

test("um aviso não encerra a medição, mas a primeira atividade sim", () => {
  const events: TaskEvent[] = [request, { ...request, seq: 2, type: "notice", text: "aviso" }];
  expect(agentStartup(task, events, false)).toEqual({ start: 0, end: null });
  events.push({ ...request, seq: 3, type: "thinking", text: "oi", ts: new Date(1500).toISOString() });
  expect(agentStartup(task, events, false)).toEqual({ start: 0, end: 1500 });
});
