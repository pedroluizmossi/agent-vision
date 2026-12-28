// Tipos e peças que várias partes da conversa usam.

import { createContext, type CSSProperties } from "react";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import type { NodeRef } from "@/api";
import { participantColor } from "@/lib/comms";
import { timeOfDay } from "@/lib/format";

export type ToolCall = Extract<MessagePart, { type: "tool-call" }>;
export type ToolResult = Extract<MessagePart, { type: "tool-result" }>;

/**
 * O resultado de uma tarefa encerrada ou, em `reply`, uma resposta de uma tarefa ainda aberta.
 */
export type TaskResult = { text: string; failed: boolean; reply?: boolean };

export const RESULT_ID = "task-result";

/** A mensagem de cada item da conversa. Só o texto do agent a repassa como `PanelPlace`. */
export const MessageId = createContext<string | null>(null);

export type AgentLink = (name: string) => NodeRef | null;

/** Cor do agent pelo nome, a mesma da aba Comunicação. */
export const agentColor = (name: string) => ({ "--chat": participantColor(name) }) as CSSProperties;

/** Horário da mensagem, discreto. */
export function MessageTime({ message }: { message: UIMessage }) {
  const at = message.createdAt ? new Date(message.createdAt) : null;
  if (!at || !Number.isFinite(at.getTime())) return null;
  const iso = at.toISOString();
  return <time dateTime={iso} className="text-muted-fg text-xs tabular-nums">{timeOfDay(iso)}</time>;
}
