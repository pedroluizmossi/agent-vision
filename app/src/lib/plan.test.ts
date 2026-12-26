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

const user = { type: "user_message", text: "vai" };
/** A chamada e o resultado dela, como chegam no log. */
const call = (id: string, input: object, { error = false, ...extra }: { error?: boolean; parent?: string } = {}) => [
  { type: "tool_call", id, name: "mcp__agent_vision__update_plan", input, ...extra },
  { type: "tool_result", id, output: error ? "recusado" : "ok", is_error: error },
];
const next = (id: string) => call(id, { advance: true });
const end = (is_error = false) => ({ type: "result", text: "", is_error });
const statuses = (...events: object[]) => planOf(transcript([user, ...events]))?.map((i) => i.status);
const steps = call("a", { steps: ["ler", "mudar", "testar"] });
const last = [...steps, ...next("b"), ...next("c")];

test("a update_plan do agent-vision: lista inteira, avanço, replanejamento e o último passo fecha com o turno", () => {
  expect(statuses(...steps)).toEqual(["in_progress", "pending", "pending"]);
  expect(statuses(...steps, ...next("b"))).toEqual(["completed", "in_progress", "pending"]);
  // O plano de um subagent e o avanço sem plano não mexem em nada.
  expect(statuses(...steps, ...call("s", { steps: ["outro"] }, { parent: "x" }))).toEqual(["in_progress", "pending", "pending"]);
  expect(statuses(...next("b"))).toBeUndefined();
  expect(statuses(...steps, ...call("b", { steps: ["ler", "refazer"], current: 2 }))).toEqual(["completed", "in_progress"]);
  expect(statuses(...last, end())).toEqual(["completed", "completed", "completed"]);
  expect(statuses(...last, end(true))).toEqual(["completed", "completed", "in_progress"]);
  expect(statuses(...steps, ...next("b"), end())).toEqual(["completed", "in_progress", "pending"]);
});

test("a chamada da update_plan recusada, ou com um passo que não existe, não muda o plano", () => {
  const start = ["in_progress", "pending", "pending"];
  expect(statuses(...steps, ...call("b", { steps: ["x", "y"], current: 5 }, { error: true }))).toEqual(start);
  expect(statuses(...steps, ...call("b", { steps: Array(13).fill("x") }, { error: true }))).toEqual(start);
  expect(statuses(...steps, ...call("b", { current: 9 }))).toEqual(start);
});

test("a update_plan vale já na chamada, enquanto espera o comando ao lado, e deixa de valer se for recusada", () => {
  const waiting = [...steps, { type: "tool_call", id: "sh", name: "Bash", input: { command: "make" } }, next("b")[0]!];
  expect(statuses(...waiting)).toEqual(["completed", "in_progress", "pending"]);
  // Dois avanços à espera contam os dois; o resultado do primeiro não o conta de novo.
  expect(statuses(...waiting, next("c")[0]!)).toEqual(["completed", "completed", "in_progress"]);
  expect(statuses(...waiting, next("c")[0]!, next("b")[1]!)).toEqual(["completed", "completed", "in_progress"]);
  expect(statuses(...waiting, call("b", {}, { error: true })[1]!)).toEqual(["in_progress", "pending", "pending"]);
  // O turno acabou sem ela rodar.
  expect(statuses(...waiting, end())).toEqual(["in_progress", "pending", "pending"]);
});

test("o último passo da update_plan só fecha no turno em que o plano andou e que não terminou perguntando", () => {
  const open = ["completed", "completed", "in_progress"];
  expect(statuses(...last, end(true), user, { type: "message", text: "É isso." }, end())).toEqual(open);
  expect(statuses(...last, { type: "message", text: "Pergunta: qual porta?" }, end())).toEqual(open);
  expect(statuses(...last, { type: "tool_call", id: "q", name: "mcp__agent_vision__question_create", input: { text: "Qual porta?" } }, end())).toEqual(open);
  // Noutro turno, o avanço explícito o fecha.
  expect(statuses(...last, end(true), user, ...next("d"), end())).toEqual(["completed", "completed", "completed"]);
  // A regra é só da `update_plan`.
  expect(statuses(...last, end(true), user, { type: "tool_call", id: "t", name: "TodoWrite", input: { todos: [{ content: "um", status: "in_progress" }] } }, end())).toEqual(["in_progress"]);
});
