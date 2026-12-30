import type { UIMessage } from "@tanstack/ai";
import type { Task, TaskStatus } from "@/api";
import { agentNotes } from "./agent-messages";
import { panelsAsText } from "./agent-panel-text";
import { asksUser } from "./asked-question";
import { requestSummary, splitCommandResults } from "./command-results";
import { taskName } from "./task-name";
import { hasOpenPermission, messageText, metadataOf, turnOf } from "./transcript";

export type IndexNote = "approved" | "approvedFailed" | "denied" | "expired" | "answer";

/** Uma linha do índice da conversa: um pedido, um turno que o agent abriu sozinho ou uma subtarefa. */
export interface IndexEntry {
  key: string;
  /** A mensagem para onde a linha leva. */
  message: string;
  /** As mensagens que a linha representa: o pedido e as respostas dele. */
  messages: string[];
  kind: "request" | "delivery" | "agent" | "subtask";
  /** Vazio quando o pedido é só anexo, ou quando o turno não veio de um pedido. */
  text: string;
  status: TaskStatus | null;
  /** Espera uma resposta do usuário. */
  asking: boolean;
  /** Quando começou, em milissegundos; `NaN` sem data. */
  at: number;
  /** O pedido foi escrito pelo daemon a partir de um clique: `text` traz só o que interessa. */
  note?: IndexNote;
  /** Quantas subtarefas entregaram resultado, numa linha `delivery`. */
  results?: number;
  task?: Task;
}

/** Símbolos de fontes de terminal (Nerd Fonts), que viram quadradinhos fora dele. */
const PRIVATE_USE = /[\uE000-\uF8FF\u{F0000}-\u{10FFFD}]/gu;

function firstLine(text: string): string {
  const lines = text.replace(PRIVATE_USE, "").split("\n").map((line) => line.trim().replace(/\s{2,}/g, " "));
  const own = lines.filter((line) => line && !line.startsWith(">"));
  return own.find((line) => /[\p{L}\p{N}]/u.test(line)) ?? own[0] ?? lines.find(Boolean)?.replace(/^>\s*/, "") ?? "";
}

/** Os textos que o daemon escreve no lugar do usuário (`assistant::outcome_message` e `manager/questions.rs`). */
const NOTES: readonly [IndexNote, RegExp][] = [
  ["approved", /^\[agent-vision\] O usuário aprovou: (.+?)\.?(?:\n|$)/],
  ["approvedFailed", /^\[agent-vision\] O usuário aprovou, mas a execução falhou: (.+?)\.?(?:\n|$)/],
  ["denied", /^\[agent-vision\] O usuário recusou: (.+?)\.(?: Não tente de novo sem ele pedir\.)?(?:\n|$)/],
  ["expired", /^\[agent-vision\] O pedido venceu sem resposta do usuário: (.+?)\.?(?:\n|$)/],
  ["answer", /^Resposta à pergunta #\d+ \("[\s\S]*?"\): ([\s\S]+)/],
];

function requestText(message: UIMessage): Pick<IndexEntry, "text" | "note"> {
  const text = requestSummary(messageText(message));
  for (const [note, pattern] of NOTES) {
    const found = pattern.exec(text)?.[1];
    if (found) return { note, text: firstLine(found.slice(0, 2000)).slice(0, 200) };
  }
  const agent = agentNotes(text)?.[0];
  return { text: firstLine((agent?.kind === "message" ? agent.body : agent ? agent.from : text).slice(0, 2000)).slice(0, 200) };
}

const time = (value: Date | string | undefined) => (value ? new Date(value).getTime() : NaN);

/** O índice da conversa de `task`, na ordem da tela. As subtarefas diretas entram logo abaixo do turno em que nasceram. */
export function conversationIndex(
  messages: ReadonlyArray<UIMessage>,
  task: Pick<Task, "id" | "asking" | "parent_id" | "questions" | "status" | "summary">,
  tree: readonly Task[],
  running: boolean,
): IndexEntry[] {
  const turns: IndexEntry[] = [];
  const names = new Map(tree.map((other) => [other.id, taskName(other)]));
  for (const message of messages) {
    const meta = metadataOf(message);
    let entry = turns.at(-1);
    const alone = message.role !== "user" && (meta?.deliveries || meta?.watched || meta?.cliTurn);
    if (message.role === "user" || alone || !entry) {
      entry = {
        key: message.id, message: message.id, messages: [], text: "",
        kind: message.role === "user" ? "request" : meta?.deliveries ? "delivery" : "agent",
        status: null, asking: false, at: time(message.createdAt),
      };
      if (message.role === "user") Object.assign(entry, requestText(message));
      else if (meta?.deliveries) {
        const from = new Set([...meta.deliveries, ...(meta.deliveryNotes ?? [])].map((item) => item.child));
        entry.results = new Set(meta.deliveries.map((item) => item.child)).size;
        entry.text = [...from].flatMap((id) => names.get(id) ?? []).join(", ");
      }
      turns.push(entry);
    }
    entry.messages.push(message.id);
    const outcome = turnOf(message)?.outcome;
    if (outcome) entry.status = outcome.isError ? "failed" : "completed";
  }
  const last = turns.at(-1);
  if (last) {
    if (running) last.status = "running";
    const open = messages.findLast((message) => message.role === "assistant");
    last.asking = asksUser(task) || (running && !!open && hasOpenPermission(open));
  }

  const out: IndexEntry[] = [];
  const children = tree.filter((other) => other.parent_id === task.id)
    .sort((a, b) => time(a.created_at) - time(b.created_at));
  turns.forEach((entry, index) => {
    const before = out.at(-1);
    // Entregas seguidas são uma linha só: o que muda de uma para a outra é a subtarefa.
    if (entry.kind === "delivery" && before?.kind === "delivery") {
      out[out.length - 1] = {
        ...before, messages: [...before.messages, ...entry.messages], status: entry.status, asking: before.asking || entry.asking,
        results: (before.results ?? 0) + (entry.results ?? 0), text: [before.text, entry.text].filter(Boolean).join(", "),
      };
    } else out.push(entry);
    const next = turns[index + 1]?.at ?? Infinity;
    while (children.length > 0 && (!(time(children[0]!.created_at) >= next) || index === turns.length - 1)) {
      const child = children.shift()!;
      out.push({
        key: `task-${child.id}`, message: entry.message, messages: [], kind: "subtask", text: taskName(child),
        status: child.status, asking: asksUser(child), at: time(child.created_at), task: child,
      });
    }
  });
  return out;
}

/** O que pede atenção: quem espera resposta e a falha que nenhum turno posterior resolveu. */
export function pendingEntries(entries: readonly IndexEntry[]): IndexEntry[] {
  const solved = entries.findLastIndex((entry) => entry.kind !== "subtask" && entry.status === "completed");
  return entries.filter((entry, index) =>
    entry.asking || (entry.status === "failed" && (entry.kind === "subtask" || index > solved)));
}

/** A entrada da mensagem no topo da tela. */
export const entryOf = (entries: readonly IndexEntry[], message: string | undefined) =>
  entries.findIndex((entry) => message !== undefined && entry.messages.includes(message));

/** Minúsculas e sem acento, com um caractere para cada um do original: as posições continuam valendo no texto da tela. */
export function fold(text: string): string {
  let out = "";
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    out += c < "\u0080" ? c.toLowerCase() : c.normalize("NFD")[0]!.toLowerCase()[0]!;
  }
  return out;
}

/** O texto como a pessoa o lê: sem as marcas do Markdown que somem na tela. */
const readable = (text: string) => text.replace(/\]\([^)\s]*\)/g, "").replace(/\*\*|__|`|\[|^#{1,6} /gm, "");

/** O que a prévia de uma linha mostra: o pedido e o começo da conclusão, que é o último texto da resposta. */
export function entryPreview(entry: IndexEntry, messages: ReadonlyArray<UIMessage>): { request: string; reply: string } {
  const clip = (text: string) => readable(panelsAsText(text)).replace(PRIVATE_USE, "").trim().slice(0, 600);
  if (entry.task) return { request: entry.text, reply: clip(entry.task.summary ?? "") };
  const own = messages.filter((message) => entry.messages.includes(message.id));
  const asked = own.find((message) => message.role === "user");
  const written = own.filter((message) => message.role === "assistant")
    .flatMap((message) => message.parts.flatMap((part) => (part.type === "text" && part.content.trim() ? part.content : [])));
  const request = asked && !entry.note ? requestSummary(messageText(asked)) : "";
  return { request: request && !agentNotes(request) ? clip(request) : entry.text, reply: clip(written.at(-1) ?? "") };
}

const folded = new WeakMap<UIMessage, string>();

/** O texto que a busca lê. Dos comandos que foram com o pedido entra o que o cartão mostra fechado, não o resultado. */
function searchable(message: UIMessage): string {
  const whole = messageText(message);
  if (message.role !== "user") return panelsAsText(whole);
  const { text, results } = splitCommandResults(whole);
  return [text, ...results.map((r) => r.command)].join("\n");
}

/** As mensagens cujo texto (pedidos e respostas) tem `query`, na ordem da conversa. */
export function findMessages(messages: ReadonlyArray<UIMessage>, query: string): string[] {
  const wanted = fold(query.trim().normalize("NFC"));
  if (!wanted) return [];
  return messages.filter((message) => {
    let text = folded.get(message);
    if (text === undefined) folded.set(message, text = fold(readable(searchable(message))));
    return text.includes(wanted);
  }).map((message) => message.id);
}

/** Os trechos de `query` no que `root` mostra, também quando passam de um elemento para outro. */
export function findRanges(root: Element, query: string): Range[] {
  const wanted = fold(query.trim().normalize("NFC"));
  if (!wanted) return [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: { node: Text; start: number }[] = [];
  let text = "";
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    nodes.push({ node, start: text.length });
    text += fold(node.data);
  }
  const place = (at: number, end: boolean) => {
    const found = nodes.findLast(({ start }) => (end ? start < at : start <= at))!;
    return [found.node, at - found.start] as const;
  };
  const out: Range[] = [];
  for (let at = text.indexOf(wanted); at >= 0; at = text.indexOf(wanted, at + wanted.length)) {
    const range = document.createRange();
    range.setStart(...place(at, false));
    range.setEnd(...place(at + wanted.length, true));
    out.push(range);
  }
  return out;
}
