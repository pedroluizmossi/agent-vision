import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { planOf } from "./plan";
import { createTranscript } from "./transcript";

const ts = "2026-12-01T00:00:00Z";
const transcript = (events: object[]) =>
  createTranscript().update(events.map((e, i) => ({ task_id: "t", seq: i + 1, ts, ...e }) as TaskEvent));

test("o plano do Claude Code sai do TaskCreate (com o número do resultado) e do TaskUpdate", () => {
  const messages = transcript([
    { type: "user_message", text: "faça chá" },
    { type: "tool_call", id: "a", name: "TaskCreate", input: { subject: "Ferver a água", activeForm: "Fervendo" } },
    { type: "tool_result", id: "a", output: "Task #1 created successfully: Ferver a água", is_error: false },
    { type: "tool_call", id: "b", name: "TaskCreate", input: { subject: "Servir" } },
    { type: "tool_result", id: "b", output: "Task #2 created successfully: Servir", is_error: false },
    { type: "tool_call", id: "c", name: "TaskCreate", input: { subject: "Falhou" } },
    { type: "tool_result", id: "c", output: "erro", is_error: true },
    { type: "tool_call", id: "d", name: "TaskUpdate", input: { taskId: "1", status: "completed" } },
    { type: "tool_call", id: "e", name: "TaskUpdate", input: { taskId: "2", status: "in_progress", subject: "Servir na xícara" } },
    { type: "tool_call", id: "f", name: "TaskUpdate", input: { taskId: "9", status: "completed" } },
  ]);
  expect(planOf(messages)).toEqual([
    { text: "Ferver a água", status: "completed" },
    { text: "Servir na xícara", status: "in_progress" },
  ]);
});

test("o TodoWrite e o plano do Codex trocam a lista inteira, e apagar tira o passo", () => {
  const messages = transcript([
    { type: "tool_call", id: "a", name: "TodoWrite", input: { todos: [{ content: "ler", status: "completed" }, { content: "mudar", status: "in_progress" }, { content: "" }] } },
    { type: "result", text: "ok", is_error: false, cost_usd: null, duration_ms: null },
    { type: "user_message", text: "continue" },
    { type: "plan", items: [{ text: "testar", status: "pending" }] },
  ]);
  expect(planOf(messages)).toEqual([{ text: "testar", status: "pending" }]);
  expect(planOf(transcript([{ type: "user_message", text: "oi" }]))).toBeNull();
  const removed = transcript([
    { type: "tool_call", id: "a", name: "TaskCreate", input: { subject: "único" } },
    { type: "tool_result", id: "a", output: "Task #1 created successfully: único", is_error: false },
    { type: "tool_call", id: "b", name: "TaskUpdate", input: { taskId: "1", status: "deleted" } },
  ]);
  expect(planOf(removed)).toBeNull();
});
