import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import { turnStatus } from "./turn-status";

const assistant = (parts: UIMessage["parts"], metadata?: object) =>
  ({ id: "a", role: "assistant", parts, ...(metadata ? { metadata } : {}) }) as UIMessage;
const user = { id: "u", role: "user", parts: [{ type: "text", content: "oi" }] } as UIMessage;

test("parada ou na fila não tem estado de turno", () => {
  expect(turnStatus({ status: "completed", waiting: null }, [])).toBeNull();
  expect(turnStatus({ status: "queued", waiting: "slot" }, [])).toBeNull();
});

test("esperar você e o segundo plano vêm antes do que a conversa mostra", () => {
  const busy = [assistant([], { streaming: { thinking: true, text: "" } })];
  expect(turnStatus({ status: "running", waiting: "permission" }, busy)).toEqual({ kind: "permission" });
  expect(turnStatus({ status: "running", waiting: "background" }, busy)).toEqual({ kind: "background" });
});

test("a nova tentativa depois de uma falha do provedor vem antes do que a conversa mostra", () => {
  const retry = { attempt: 2, max: 10, reason: "500", at: "2026-12-22T12:00:00Z" };
  const busy = [assistant([], { streaming: { thinking: true, text: "" } })];
  expect(turnStatus({ status: "running", waiting: null, retry }, busy)).toEqual({ kind: "retry", retry });
  expect(turnStatus({ status: "failed", waiting: null, retry }, busy)).toBeNull();
});

test("pensando, escrevendo, a ferramenta que ainda não respondeu, ou só trabalhando", () => {
  const running = { status: "running", waiting: null } as const;
  expect(turnStatus(running, [user])).toEqual({ kind: "working" });
  expect(turnStatus(running, [assistant([], { streaming: { thinking: true, text: "hmm" } })])).toEqual({ kind: "thinking" });
  expect(turnStatus(running, [assistant([], { streaming: { thinking: false, text: "Vou" } })])).toEqual({ kind: "writing" });
  const parts = [
    { type: "tool-call", id: "c1", name: "Read", input: { file_path: "a.ts" }, state: "input-complete" },
    { type: "tool-result", toolCallId: "c1", content: "ok", state: "complete" },
    { type: "tool-call", id: "c2", name: "Bash", input: { command: "cargo test" }, state: "input-complete" },
  ] as UIMessage["parts"];
  expect(turnStatus(running, [assistant(parts)])).toMatchObject({ kind: "tool", id: "c2", message: "a", name: "Bash", detail: "cargo test" });
  // `file_change` e `web_search` do Codex chegam prontos, sem resultado: não prendem o estado.
  const codex = [
    { type: "tool-call", id: "call-3", name: "file_change", input: { changes: [] }, state: "input-complete" },
  ] as UIMessage["parts"];
  expect(turnStatus(running, [assistant(codex)])).toEqual({ kind: "working" });
  expect(turnStatus(running, [assistant(parts.slice(0, 2))])).toEqual({ kind: "working" });
});

const start = "2026-12-22T12:00:00Z";
const busy = { status: "running", waiting: null } as const;
const call = (id: string, name: string, input: object) => ({ type: "tool-call", id, name, input, state: "input-complete" }) as UIMessage["parts"][number];

test("a ferramenta diz desde quando roda e quais rodam junto", () => {
  const parts = ["c1", "c2", "c3"].map((id) => call(id, "Bash", { command: id }));
  const now = turnStatus(busy, [assistant(parts, { spans: { c1: { start } } })]);
  expect(now).toMatchObject({ kind: "tool", id: "c1", detail: "c1", since: start, others: [{ id: "c2" }, { id: "c3" }] });
});

test("uma leitura ao lado não tira da linha o comando que segura o agent", () => {
  const parts = [call("c1", "Bash", { command: "cargo test" }), call("c2", "Read", { file_path: "a.log" })];
  expect(turnStatus(busy, [assistant(parts)])).toMatchObject({ id: "c1", others: [{ id: "c2", detail: "a.log" }] });
  // Sem comando, vale a última coisa que ele começou.
  expect(turnStatus(busy, [assistant([call("c0", "Glob", { pattern: "*" }), parts[1]!])])).toMatchObject({ id: "c2" });
});

test("com o agent livre, a linha diz o que ainda roda", () => {
  const free = { status: "running", waiting: "background" } as const;
  const parts = [call("c1", "Bash", { command: "gh pr checks" }), call("c2", "Bash", { command: "cargo test" })];
  expect(turnStatus(free, [assistant(parts, { spans: { c1: { start } } })])).toMatchObject({
    kind: "background", call: { id: "c1", detail: "gh pr checks", since: start }, others: [{ id: "c2" }],
  });
  // O turno da CLI já acabou: nenhuma chamada aberta.
  expect(turnStatus(free, [user])).toEqual({ kind: "background" });
  // Uma pergunta no meio abre outra resposta, e o comando segue na de antes. O de um turno que passou não roda mais.
  const asked = [assistant(parts.slice(0, 1), { spans: { c1: { start } } }), user, assistant([])];
  expect(turnStatus({ ...free, started_at: start }, asked)).toMatchObject({ call: { id: "c1", message: "a" } });
  expect(turnStatus({ ...free, started_at: "2026-12-22T13:00:00Z" }, asked)).toEqual({ kind: "background" });
});

test("a ferramenta do subagente diz de quem é, e a chamada que o abriu não conta como outra", () => {
  const spawn = call("s", "Agent", { description: "Procurar usos" });
  const nested = call("n", "Bash", { command: "rg usos" });
  const parents = { n: "s" };
  const now = turnStatus(busy, [assistant([spawn, nested], { parents })]);
  expect(now).toMatchObject({ id: "n", parent: "s", detail: "rg usos" });
  expect(now).not.toHaveProperty("others");
  // Parado entre uma ferramenta e outra, aparece o subagente; e o que o agent faz por conta própria vem antes.
  expect(turnStatus(busy, [assistant([spawn], { parents })])).toMatchObject({ id: "s", detail: "Procurar usos" });
  expect(turnStatus(busy, [assistant([spawn, nested, call("r", "Read", { file_path: "b" })], { parents })])).toMatchObject({ id: "r", others: [{ id: "n" }] });
});
