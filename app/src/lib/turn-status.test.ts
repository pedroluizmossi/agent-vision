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
  expect(turnStatus(running, [assistant(parts)])).toEqual({ kind: "tool", id: "c2", name: "Bash", detail: "cargo test" });
  // `file_change` e `web_search` do Codex chegam prontos, sem resultado: não prendem o estado.
  const codex = [
    { type: "tool-call", id: "call-3", name: "file_change", input: { changes: [] }, state: "input-complete" },
  ] as UIMessage["parts"];
  expect(turnStatus(running, [assistant(codex)])).toEqual({ kind: "working" });
  expect(turnStatus(running, [assistant(parts.slice(0, 2))])).toEqual({ kind: "working" });
});

test("a ferramenta diz desde quando roda e quantas outras rodam junto", () => {
  const start = "2026-12-22T12:00:00Z";
  const parts = ["c1", "c2", "c3"].map((id) => ({ type: "tool-call", id, name: "Bash", input: { command: id }, state: "input-complete" })) as UIMessage["parts"];
  expect(turnStatus({ status: "running", waiting: null }, [assistant(parts, { spans: { c3: { start } } })]))
    .toEqual({ kind: "tool", id: "c3", name: "Bash", detail: "c3", since: start, more: 2 });
});
