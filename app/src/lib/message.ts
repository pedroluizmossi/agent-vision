// A única leitura de uma mensagem: o que quem mandou escreveu, o que foi junto e quem pediu. O daemon grava tudo separado
// (`crates/core/src/model/message.rs`), então nenhuma tela recorta texto: balão, índice, busca, linha do tempo, fila, ↑, nome e avisos leem daqui.
import i18next from "i18next";
import type { UIMessage } from "@tanstack/ai";
import type { MessageAuthor, MessageOrigin, MessagePart } from "@/bindings/core";
import { agentName } from "./agent-messages";

export type PartOf<T extends MessagePart["type"]> = Extract<MessagePart, { type: T }>;

/** O que o evento, a fila, a tarefa e a sessão têm em comum. */
export interface Said {
  text: string;
  parts?: MessagePart[];
  origin?: MessageOrigin;
  plugin?: string;
  author?: MessageAuthor;
  from?: string;
}

export interface ReadMessage extends Said {
  parts: MessagePart[];
  /** O que vira cartão, na ordem em que o agent leu; cada comando é um. */
  cards: MessagePart[];
  references: PartOf<"reference">[];
  screen?: PartOf<"screen">;
  /** O texto responde a esta pergunta. */
  answer?: PartOf<"answer">;
  /** O texto é um aviso do agent-vision ou da CLI. */
  notice?: PartOf<"notice">;
  /** Mensagens de outros agents que a CLI gravou como se fossem do usuário. */
  notes: PartOf<"agent_note">[];
}

const CARDS: ReadonlySet<MessagePart["type"]> = new Set(["reference", "commands", "plan", "conversation", "plugin", "context", "unknown"]);

/** O que o transcript guarda de uma mensagem do usuário, no formato do evento. */
function said(message: UIMessage): Said {
  const { sent, origin, plugin, author, from } = (message as { metadata?: Omit<Said, "text" | "parts"> & { sent?: MessagePart[] } }).metadata ?? {};
  return { text: message.parts.map((part) => (part.type === "text" ? part.content : "")).join(""), parts: sent, origin, plugin, author, from };
}

export function readMessage(source: Said | UIMessage): ReadMessage {
  const { parts = [], ...message } = "role" in source ? said(source) : source;
  const of = <T extends MessagePart["type"]>(type: T) => parts.filter((part): part is PartOf<T> => part.type === type);
  return {
    ...message,
    parts,
    cards: parts.filter((part) => CARDS.has(part.type))
      .flatMap((part) => (part.type === "commands" ? part.results.map((result): MessagePart => ({ type: "commands", results: [result] })) : part)),
    references: of("reference"),
    screen: of("screen").at(-1),
    answer: of("answer").at(-1),
    notice: of("notice").at(-1),
    notes: of("agent_note").map((note) => ({ ...note, from: agentName(note.from) })),
  };
}

/** O nome de uma parte numa lista. */
export function partName(part: MessagePart): string {
  switch (part.type) {
    case "reference": return part.label.trim() || i18next.t("context.gitStatus");
    case "commands": return part.results.map((result) => result.command.trim()).join(", ");
    case "plugin": return part.title;
    case "screen": return part.label;
    case "plan": return part.profile ? i18next.t("transcript.plan.profile", { name: part.profile }) : i18next.t("orch.start");
    case "notice": return part.subject;
    case "agent_note": return part.idle || !part.body.trim() ? agentName(part.from) : part.body.trim();
    case "context": return part.title;
    case "conversation": return i18next.t("transcript.conversation");
    case "answer": return part.question;
    case "unknown": return i18next.t("part.unknown");
  }
}

/** A mensagem numa linha de lista, num título ou numa prévia: o assunto de um aviso, o que foi escrito ou, sem texto, os nomes das partes. */
export function messageSummary(source: Said | UIMessage): string {
  const { text, parts, notice } = readMessage(source);
  if (notice) return notice.subject;
  return text.trim() ? text : parts.map(partName).filter(Boolean).join(", ");
}

/** Foi o usuário que escreveu, ou não se sabe de quem é. */
export const fromUser = ({ origin, author, from, notice, notes }: ReadMessage) =>
  (!origin || origin === "user") && !author && !from && !notice && notes.length === 0;

/** A última tela que estas mensagens contaram ao agent. */
export const lastScreen = (sources: readonly (Said | UIMessage)[]) =>
  sources.flatMap((source) => readMessage(source).screen ?? []).at(-1);

/** O limite do daemon para o texto de uma referência. */
const MAX_TEXT = 8_000;

/** A parte como ela pode ir numa mensagem nova; `null` nas que só o agent-vision escreve. O contexto da CLI vai como uma referência. */
export function citable(part: MessagePart): MessagePart | null {
  switch (part.type) {
    case "reference": {
      const { shortened: _, ...whole } = part;
      return whole;
    }
    case "context": return { type: "reference", kind: "other", label: part.title, text: part.text.slice(0, MAX_TEXT) };
    case "screen":
    case "commands":
    case "plan":
    case "conversation":
    case "answer":
    case "plugin": return part;
    default: return null;
  }
}

/** O que volta ao campo com uma mensagem que já foi enviada. */
export const returnable = (parts: readonly MessagePart[] | undefined): MessagePart[] => (parts ?? []).flatMap((part) => citable(part) ?? []);

/** Só o que faz sentido levar de uma conversa para outra. */
export const portable = (parts: readonly MessagePart[] | undefined): MessagePart[] =>
  returnable(parts).filter((part) => part.type === "reference" || part.type === "plugin");

export const sameParts = (a: readonly MessagePart[] | undefined, b: readonly MessagePart[] | undefined) =>
  JSON.stringify(returnable(a)) === JSON.stringify(returnable(b));

/** O idioma em que o agent lê a introdução das referências: ausente é português. */
export const messageLang = () => (i18next.language?.startsWith("en") ? "en" : undefined);

/** Um pedido para o ↑: o texto e o que foi com ele. */
export interface PastPrompt {
  text: string;
  parts?: MessagePart[];
}

/** O que uma lista acha, além do texto: o nome e o endereço do que a mensagem citou (o mesmo que o daemon indexa). */
export const citedNames = (parts: readonly MessagePart[] | undefined): string => (parts ?? [])
  .flatMap((part) => (part.type === "reference" || part.type === "plugin" ? [partName(part), part.url ?? ""] : [])).join(" ");
