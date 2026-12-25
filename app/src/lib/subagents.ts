import type { UIMessage } from "@tanstack/ai";
import { agentToolCall } from "./agent-messages";
import { metadataOf } from "./transcript";

export type SubagentStatus = "running" | "completed" | "failed" | "stopped";

/** Um subagente interno aberto pela própria CLI (Claude Code, Codex, Oh My Pi) ao longo da conversa. */
export interface ConversationSubagent {
  /** ID da chamada de ferramenta (`tool-call`) que abriu o subagente. */
  id: string;
  /** Título principal (descrição, nome(s), tipo ou nome da ferramenta). */
  title: string;
  /** Nomes dos subagentes/teammates/workers quando informados. */
  names: string[];
  /** Tipo do subagente (`web-fetch`, `Explore`, `explorer`...), quando informado. */
  agentType: string | null;
  /** Worker criado via `vibe_spawn`. */
  worker: boolean;
  /** Quantas chamadas de ferramenta esse subagente fez (quando a CLI informa `parent`). */
  tools: number;
  status: SubagentStatus;
}

type ToolCallPart = Extract<UIMessage["parts"][number], { type: "tool-call" }>;
type ToolResultPart = Extract<UIMessage["parts"][number], { type: "tool-result" }>;

/**
 * Lista os subagentes internos que a CLI abriu na conversa, na ordem em que apareceram.
 * Diferente das subtarefas delegadas pelo agent-vision (`TaskTree`), esses subagentes vivem dentro
 * da própria CLI e chegam como chamadas de ferramenta (`Agent`, `Task`, `spawn_agent`, `vibe_spawn`, `task`).
 */
export function conversationSubagents(
  messages: ReadonlyArray<UIMessage>,
  running = false,
): ConversationSubagent[] {
  const results = new Map<string, ToolResultPart>();
  const toolCounts = new Map<string, number>();

  for (const message of messages) {
    const parents = metadataOf(message)?.parents;
    for (const part of message.parts) {
      if (part.type === "tool-result") {
        results.set(part.toolCallId, part);
      } else if (part.type === "tool-call" && parents) {
        const parentId = parents[part.id];
        if (parentId && parentId !== part.id) {
          toolCounts.set(parentId, (toolCounts.get(parentId) ?? 0) + 1);
        }
      }
    }
  }

  const out: ConversationSubagent[] = [];
  for (const message of messages) {
    for (const part of message.parts) {
      if (part.type !== "tool-call") continue;
      const call: ToolCallPart = part;
      const parsed = agentToolCall(call.name, call.input);
      if (parsed?.kind !== "spawn") continue;

      const result = results.get(call.id);
      const status: SubagentStatus = result?.state === "error"
        ? "failed"
        : result
          ? "completed"
          : running
            ? "running"
            : "stopped";

      const title = parsed.description
        ?? (parsed.names.length > 0 ? parsed.names.join(", ") : null)
        ?? parsed.agentType
        ?? call.name;

      out.push({
        id: call.id,
        title,
        names: parsed.names,
        agentType: parsed.agentType,
        worker: parsed.worker,
        tools: toolCounts.get(call.id) ?? 0,
        status,
      });
    }
  }
  return out;
}
