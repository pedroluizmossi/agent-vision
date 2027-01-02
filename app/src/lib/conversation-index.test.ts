import { expect, test } from "vitest";
import type { Task, TaskEvent } from "@/api";
import { commandsPart } from "@/test/fixtures";
import { conversationIndex, entryOf, entryPreview, findMessages, findRanges, fold, pendingEntries } from "./conversation-index";
import { firstNew, furthest, newReplies, seenAll } from "./last-seen";
import { transcriptMessages, withPartialText } from "./transcript";
import type { MessagePart } from "@/bindings/core";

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
  expect(firstNew(messages, seenAll(messages.slice(0, 2)))).toEqual({ id: messages[2]!.id, part: 0, grown: false });
  expect(firstNew(messages, { id: seen.id, parts: 0, chars: 0 })).toEqual({ id: seen.id, part: 0, grown: false });
  expect(firstNew(messages, seenAll(messages))).toBeUndefined();
  expect(firstNew(messages, { id: "sumiu", parts: 1, chars: 0 })).toBeUndefined();
});

test("a resposta que cresceu é nova a partir da primeira parte não vista, também quando só o texto continuou", () => {
  const tool = (minute: number, id: string) => [
    event(minute, { type: "tool_call", id, name: "Bash", input: {} }), event(minute, { type: "tool_result", id, output: "ok", is_error: false }),
  ];
  const start = [event(0, { type: "user_message", text: "faz" }), event(1, { type: "message", text: "Comecei." }), event(1, { type: "tool_call", id: "x", name: "Bash", input: {} })];
  const before = transcriptMessages(start);
  const id = before[1]!.id;
  const grown = transcriptMessages([...start, event(2, { type: "tool_result", id: "x", output: "ok", is_error: false }), event(2, { type: "message", text: "Continuei." }), ...tool(3, "y")]);
  // A saída da ferramenta já vista (parte 2) aparece dentro dela: a linha vai para o texto.
  expect(firstNew(grown, seenAll(before))).toEqual({ id, part: 3, grown: true });
  expect(newReplies(grown, firstNew(grown, seenAll(before))!)).toBe(0);
  expect(firstNew(transcriptMessages([...start, event(2, { type: "thinking", text: "hum" })]), seenAll(before))).toBeUndefined();

  const writing = (text: string) => withPartialText(before, { task_id: "t", seq, thinking: false, text });
  const seen = seenAll(writing("Estou"));
  expect(firstNew(writing("Estou"), seen)).toBeUndefined();
  expect(firstNew(writing("Estou lendo"), seen)).toEqual({ id, part: 2, grown: true });
  expect(firstNew(transcriptMessages([...start, event(2, { type: "message", text: "Estou lendo tudo." })]), seen)).toEqual({ id, part: 2, grown: true });
});

test("a marca do que foi visto só anda para a frente, e as respostas novas são contadas", () => {
  const early = seenAll(messages.slice(0, 2));
  const late = seenAll(messages);
  expect(furthest(messages, late, early)).toBe(late);
  expect(furthest(messages, early, late)).toBe(late);
  expect(furthest(messages, undefined, early)).toBe(early);
  expect(newReplies(messages, firstNew(messages, early)!)).toBe(2);
});

test("o aviso vira rótulo e assunto, a resposta diz que é uma, e os símbolos de terminal somem", () => {
  const entry = (text: string, ...parts: MessagePart[]) => {
    const [found] = conversationIndex(transcriptMessages([event(0, { type: "user_message", text, parts })]), task, [], false);
    return [found!.note, found!.text];
  };
  for (const kind of ["approved", "approved_failed", "denied", "expired"] as const) {
    expect(entry("[agent-vision] aviso inteiro", { type: "notice", kind, subject: "Apagar" })).toEqual([kind, "Apagar"]);
  }
  expect(entry("sim, pode", { type: "answer", number: 1, question: "Depois da prévia (fixa)?" })).toEqual(["answer", "sim, pode"]);
  expect(entry("\uE0B0 \uF07C \u{F0A7D}\n\uF07C …/parkoon \uE0A0 main")).toEqual([undefined, "…/parkoon main"]);
});

test("a tela atual e o aviso inteiro ficam fora da linha, da prévia e da busca", () => {
  const chat = transcriptMessages([
    event(0, { type: "user_message", text: "manda pra frente", parts: [{ type: "screen", kind: "task", label: "loja nova", target: "071f8a51", line: "[Tela atual: loja nova]" }] }), result(1),
    event(2, { type: "user_message", text: "a 7000", parts: [{ type: "answer", number: 4, question: "Qual porta?" }] }), result(3),
    event(4, { type: "user_message", text: '[agent-vision] O usuário aprovou: Delegar X.\n\nResultado:\n{"status":"queued","project":"site","returns":"avisa"}', parts: [{ type: "notice", kind: "approved", subject: "Delegar X" }] }),
  ]);
  const entries = conversationIndex(chat, task, [], false);
  expect(entries.map((e) => e.text)).toEqual(["manda pra frente", "a 7000", "Delegar X"]);
  expect(entries.map((e) => entryPreview(e, chat).request)).toEqual(["manda pra frente", "a 7000", "Delegar X"]);
  for (const query of ["tela atual", "071f8a51", "loja nova", "returns", "Resultado"]) expect(findMessages(chat, query)).toEqual([]);
  expect(findMessages(chat, "porta")).toEqual([entries[1]!.message]);
  expect(findMessages(chat, "site")).toEqual([entries[2]!.message]);
});

test("cada linha diz quem pediu", () => {
  const chat = transcriptMessages([event(0, { type: "user_message", text: "um", origin: "user" }), event(1, { type: "user_message", text: "dois", origin: "automation" }), event(2, { type: "user_message", text: "três" })]);
  expect(conversationIndex(chat, task, [], false).map((entry) => entry.origin)).toEqual(["user", "automation", "unknown"]);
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

test("o resultado dos comandos fica fora da linha, da prévia e da busca; sem texto, valem os comandos", () => {
  const chat = transcriptMessages([
    event(0, { type: "user_message", text: "e agora?", parts: [commandsPart("cargo test")] }), result(1),
    event(2, { type: "user_message", text: "", parts: [commandsPart("pnpm build\n", "git push")] }), result(3),
    event(4, { type: "user_message", text: "sim", parts: [{ type: "answer", number: 1, question: "Pode?" }, commandsPart("ls")] }), result(5),
  ]);
  const entries = conversationIndex(chat, task, [], false);
  expect(entries.map((e) => e.text)).toEqual(["e agora?", "pnpm build, git push", "sim"]);
  expect(entries.map((e) => entryPreview(e, chat).request)).toEqual(["e agora?", "pnpm build, git push", "sim"]);
  for (const query of ["exit_code", "saida do terminal"]) expect(findMessages(chat, query)).toEqual([]);
  // O cartão mostra o comando, então a busca o acha.
  expect(findMessages(chat, "cargo test")).toEqual([entries[0]!.message]);
  expect(findMessages(chat, "git push")).toEqual([entries[1]!.message]);
});
