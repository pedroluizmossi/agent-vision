import { expect, test } from "vitest";
import type { Task, TaskEvent } from "@/api";
import { conversationIndex, entryOf, findMessages, findRanges, fold, pendingEntries } from "./conversation-index";
import { firstNew } from "./last-seen";
import { transcriptMessages } from "./transcript";

const at = (minute: number) => `2026-12-26T10:${String(minute).padStart(2, "0")}:00Z`;
let seq = 0;
const event = (minute: number, kind: object) => ({ task_id: "t", seq: ++seq, ts: at(minute), ...kind }) as TaskEvent;
const result = (minute: number, is_error = false) => event(minute, { type: "result", text: "", is_error, cost_usd: 0.1, duration_ms: 1000 });
const task = { id: "t", parent_id: null, status: "completed", summary: null } as unknown as Task;
const child = (id: string, minute: number, extra: object = {}) =>
  ({ id, parent_id: "t", prompt: id, title: id, role: null, status: "completed", created_at: at(minute), summary: null, ...extra }) as unknown as Task;

const messages = transcriptMessages([
  event(0, { type: "user_message", text: "> citado\n\nabre o PR da correção" }),
  event(1, { type: "message", text: "Abri o **PR** da imagem. O `CI` roda." }),
  result(2, true),
  event(3, { type: "user_message", text: "corrige" }),
  event(4, { type: "message", text: "Corrigi a contagem." }),
  result(5),
  event(8, { type: "cli_turn", summary: "terminou" }),
  event(8, { type: "message", text: "O CI passou." }),
  result(9),
]);

test("uma linha por pedido ou turno do agent, com as subtarefas no turno em que nasceram", () => {
  const entries = conversationIndex(messages, task, [child("depois", 6), child("primeiro", 1), child("neta", 1, { parent_id: "x" })], false);
  expect(entries.map((e) => [e.kind, e.text, e.status])).toEqual([
    ["request", "abre o PR da correção", "failed"],
    ["subtask", "primeiro", "completed"],
    ["request", "corrige", "completed"],
    ["subtask", "depois", "completed"],
    ["agent", "", "completed"],
  ]);
  expect(entryOf(entries, messages[1]!.id)).toBe(0);
  expect(entryOf(entries, undefined)).toBe(-1);
});

test("a falha resolvida por um turno seguinte não fica pendente; pergunta e subtarefa que falhou ficam", () => {
  const entries = conversationIndex(messages, { ...task, asking: true }, [child("quebrou", 1, { status: "failed" })], false);
  expect(pendingEntries(entries).map((e) => e.text || e.kind)).toEqual(["quebrou", "agent"]);
  const failed = conversationIndex(messages.slice(0, 2), task, [], false);
  expect(pendingEntries(failed)).toHaveLength(1);
});

test("a busca ignora acento, caixa e as marcas do Markdown", () => {
  expect(findMessages(messages, "CORRECAO")).toEqual([messages[0]!.id]);
  expect(findMessages(messages, "o pr da")).toEqual([messages[0]!.id, messages[1]!.id]);
  expect(findMessages(messages, "o ci")).toEqual([messages[1]!.id, messages.at(-1)!.id]);
  expect(findMessages(messages, "  ")).toEqual([]);
  expect(fold("Ação İ")).toHaveLength(6);
});

test("o trecho encontrado pode passar de um elemento para outro", () => {
  const root = document.createElement("p");
  root.innerHTML = "Abri o <strong>PR</strong> da correção";
  expect(findRanges(root, "o pr da").map(String)).toEqual(["o PR da"]);
  expect(findRanges(root, "correcao").map(String)).toEqual(["correção"]);
});

test("o que é novo começa depois da última mensagem vista, ou nela se a resposta cresceu", () => {
  const seen = messages[1]!;
  expect(firstNew(messages, undefined)).toBeUndefined();
  expect(firstNew(messages, { id: seen.id, parts: seen.parts.length })).toBe(messages[2]!.id);
  expect(firstNew(messages, { id: seen.id, parts: 0 })).toBe(seen.id);
  expect(firstNew(messages, { id: messages.at(-1)!.id, parts: 9 })).toBeUndefined();
  expect(firstNew(messages, { id: "sumiu", parts: 1 })).toBeUndefined();
});
