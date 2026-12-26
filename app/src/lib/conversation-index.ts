import type { UIMessage } from "@tanstack/ai";
import type { Task, TaskStatus } from "@/api";
import { agentNotes } from "./agent-messages";
import { panelsAsText } from "./agent-panel-text";
import { asksUser } from "./asked-question";
import { taskName } from "./task-name";
import { hasOpenPermission, messageText, metadataOf, turnOf } from "./transcript";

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
  task?: Task;
}

const firstLine = (text: string) => text.split("\n").map((line) => line.trim()).find((line) => line && !line.startsWith(">"))
  ?? text.trim().replace(/^>\s*/, "").split("\n")[0]!;

function requestText(message: UIMessage): string {
  const text = messageText(message);
  const note = agentNotes(text)?.[0];
  return firstLine((note?.kind === "message" ? note.body : note ? note.from : text).slice(0, 2000)).slice(0, 200);
}

const time = (value: Date | string | undefined) => (value ? new Date(value).getTime() : NaN);

/** O índice da conversa de `task`, na ordem da tela. As subtarefas diretas entram logo abaixo do turno em que nasceram. */
export function conversationIndex(
  messages: ReadonlyArray<UIMessage>,
  task: Pick<Task, "id" | "asking" | "parent_id" | "questions" | "status" | "summary">,
  tree: readonly Task[],
  running: boolean,
): IndexEntry[] {
  const turns: (IndexEntry & { at: number })[] = [];
  for (const message of messages) {
    const meta = metadataOf(message);
    let entry = turns.at(-1);
    const alone = message.role !== "user" && (meta?.deliveries || meta?.cliTurn);
    if (message.role === "user" || alone || !entry) {
      entry = {
        key: message.id, message: message.id, messages: [], text: message.role === "user" ? requestText(message) : "",
        kind: message.role === "user" ? "request" : meta?.deliveries ? "delivery" : "agent",
        status: null, asking: false, at: time(message.createdAt),
      };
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
  turns.forEach(({ at: _, ...entry }, index) => {
    out.push(entry);
    const next = turns[index + 1]?.at ?? Infinity;
    while (children.length > 0 && (!(time(children[0]!.created_at) >= next) || index === turns.length - 1)) {
      const child = children.shift()!;
      out.push({
        key: `task-${child.id}`, message: entry.message, messages: [], kind: "subtask", text: taskName(child),
        status: child.status, asking: asksUser(child), task: child,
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

const folded = new WeakMap<UIMessage, string>();

/** As mensagens cujo texto (pedidos e respostas) tem `query`, na ordem da conversa. */
export function findMessages(messages: ReadonlyArray<UIMessage>, query: string): string[] {
  const wanted = fold(query.trim().normalize("NFC"));
  if (!wanted) return [];
  return messages.filter((message) => {
    let text = folded.get(message);
    if (text === undefined) folded.set(message, text = fold(readable(panelsAsText(messageText(message)))));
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
