import { createContext } from "react";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import type { ProviderRetry } from "@/bindings/core";
import type { Task } from "@/api";
import { toolSummary } from "@/lib/format";
import { metadataOf } from "@/lib/transcript";

/**
 * O que o turno faz agora, para a linha acima do campo da conversa: uma coisa por vez, da que mais pede atenção
 * (o agent espera você) à mais genérica (trabalhando). `null` com a tarefa parada ou ainda na fila.
 */
export type TurnStatus =
  | { kind: "permission" }
  | { kind: "background" }
  | { kind: "retry"; retry: ProviderRetry }
  | { kind: "thinking" }
  | { kind: "writing" }
  /** `since`: quando a chamada começou. `more`: quantas outras ainda rodam junto. `ended`: já acabou, e a linha a segura. */
  | { kind: "tool"; id: string; name: string; detail: string; since?: string; more?: number; ended?: boolean }
  | { kind: "working" };

type ToolCall = Extract<MessagePart, { type: "tool-call" }>;

export type PartialMode = "thinking" | "writing" | null;

export function turnStatus(
  task: Pick<Task, "status" | "waiting" | "retry">,
  messages: ReadonlyArray<UIMessage>,
  partialMode?: PartialMode,
): TurnStatus | null {
  if (task.status !== "running") return null;
  if (task.waiting === "permission") return { kind: "permission" };
  if (task.waiting === "background") return { kind: "background" };
  if (task.retry) return { kind: "retry", retry: task.retry };
  if (partialMode) return { kind: partialMode };
  const last = messages.at(-1);
  if (!last || last.role !== "assistant") return { kind: "working" };
  const streaming = metadataOf(last)?.streaming;
  if (streaming?.thinking) return { kind: "thinking" };
  if (streaming) return { kind: "writing" };
  const answered = new Set(last.parts.flatMap((p) => (p.type === "tool-result" ? [p.toolCallId] : [])));
  // Nas conversas gravadas até a 0.24, `file_change` e `web_search` do Codex nunca recebem resultado.
  const open = last.parts.filter((p): p is ToolCall =>
    p.type === "tool-call" && !answered.has(p.id) && p.name !== "file_change" && p.name !== "web_search");
  const pending = open.at(-1);
  if (pending) {
    const since = metadataOf(last)?.spans?.[pending.id]?.start;
    return {
      kind: "tool", id: pending.id, name: pending.name, detail: toolSummary(pending.input),
      ...(since && { since }), ...(open.length > 1 && { more: open.length - 1 }),
    };
  }
  return { kind: "working" };
}

export interface CallInLine {
  /** A chamada que a linha mostra, com o comando e o tempo. */
  call: string | null;
  /** A linha já diz que o agent trabalha. */
  busy: boolean;
}

/**
 * O que a linha acima do campo já mostra: a conversa não repete o comando, o sinal de andamento dele nem o **Trabalhando…**.
 * O valor padrão vale onde não há essa linha (sessão local, subagente).
 */
export const CallInStatusLine = createContext<CallInLine>({ call: null, busy: false });
