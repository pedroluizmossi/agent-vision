// Tipos e peças que várias partes da conversa usam.

import { createContext, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import type { NodeRef } from "@/api";
import { participantColor } from "@/lib/comms";
import { timeOfDay } from "@/lib/format";
import { metadataOf } from "@/lib/transcript";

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

/** A hora da mensagem. A da resposta é a do fim dela; a dica diz quando começou. */
export function MessageTime({ message }: { message: UIMessage }) {
  const { t } = useTranslation();
  const start = message.createdAt ? new Date(message.createdAt) : null;
  const turn = message.role === "assistant" ? metadataOf(message)?.turn : undefined;
  const end = turn?.endedAt ?? turn?.lastAt;
  const at = end ? new Date(end) : start;
  if (!at || !Number.isFinite(at.getTime())) return null;
  const iso = at.toISOString();
  const began = end && start && Number.isFinite(start.getTime()) ? t("transcript.startedAt", { time: timeOfDay(start.toISOString()) }) : undefined;
  return <time dateTime={iso} title={began} className="text-muted-fg text-xs tabular-nums">{timeOfDay(iso)}</time>;
}
