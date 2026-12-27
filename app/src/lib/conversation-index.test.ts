import { expect, test } from "vitest";
import type { Task, TaskEvent } from "@/api";
import { conversationIndex, entryOf, entryPreview, findMessages, findRanges, fold, pendingEntries } from "./conversation-index";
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

test("o texto que o daemon escreve vira rótulo e assunto, e os símbolos de terminal somem", () => {
  const text = (value: string) => {
    const [entry] = conversationIndex(transcriptMessages([event(0, { type: "user_message", text: value })]), task, [], false);
    return [entry!.note, entry!.text];
  };
  expect(text("[agent-vision] O usuário aprovou: Abrir ou atualizar o PR.\n\nResultado:\nok")).toEqual(["approved", "Abrir ou atualizar o PR"]);
  expect(text("[agent-vision] O usuário aprovou, mas a execução falhou: Abrir o PR.\n\nErro: x")).toEqual(["approvedFailed", "Abrir o PR"]);
  expect(text("[agent-vision] O usuário recusou: Apagar. Não tente de novo sem ele pedir.")).toEqual(["denied", "Apagar"]);
  expect(text("[agent-vision] O pedido venceu sem resposta do usuário: Apagar.")).toEqual(["expired", "Apagar"]);
  expect(text('Resposta à pergunta #1 ("Depois da prévia (fixa)?"): sim, pode')).toEqual(["answer", "sim, pode"]);
  expect(text("\uE0B0 \uF07C \u{F0A7D}\n\uF07C …/parkoon \uE0A0 main")).toEqual([undefined, "…/parkoon main"]);
});

test("entregas seguidas viram uma linha com o nome das subtarefas", () => {
  const delivery = (minute: number, id: string) => [
    event(minute, { type: "delivery", items: [{ delivery: `d-${id}`, child: id, status: "completed", summary: null }] }),
    event(minute, { type: "message", text: `li ${id}` }), result(minute),
  ];
  const chat = transcriptMessages([event(0, { type: "user_message", text: "revisa" }), result(1), ...delivery(5, "a"), ...delivery(6, "b")]);
  const entries = conversationIndex(chat, task, [child("a", 0), child("b", 0)], false);
  const merged = entries.at(-1)!;
  expect(entries.filter((e) => e.kind === "delivery")).toHaveLength(1);
  expect(merged).toMatchObject({ results: 2, text: "a, b", status: "completed" });
  expect(entryOf(entries, chat.at(-1)!.id)).toBe(entries.length - 1);
});

test("a prévia traz o pedido inteiro e o último texto da resposta", () => {
  const chat = transcriptMessages([
    event(0, { type: "user_message", text: "corrige\ne abre o PR" }),
    event(1, { type: "message", text: "Vou olhar." }), event(2, { type: "message", text: "Abri o **PR**." }), result(3),
  ]);
  const [entry] = conversationIndex(chat, task, [], false);
  expect(entryPreview(entry!, chat)).toEqual({ request: "corrige\ne abre o PR", reply: "Abri o PR." });
});
