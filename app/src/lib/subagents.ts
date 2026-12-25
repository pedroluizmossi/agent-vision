import type { UIMessage } from "@tanstack/ai";
import { agentNotes, agentToolCall } from "./agent-messages";
import { messageText, metadataOf } from "./transcript";

export type SubagentStatus = "running" | "completed" | "failed" | "stopped";

/** Um subagente interno aberto pela própria CLI (Claude Code, Codex, Oh My Pi, Antigravity) ao longo da conversa. */
export interface ConversationSubagent {
  /** ID da chamada de ferramenta (`tool-call`) que abriu o subagente. */
  id: string;
  /** A mensagem da conversa em que a chamada está. */
  messageId: string;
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
  /** As sessões que a chamada diz ter aberto: os subagentes dela no histórico da CLI (`lib/cli-subagents.ts`). */
  sessions: string[];
  /** Os nomes deles nesse histórico ([`openedNames`]). */
  opened: string[];
  /** A resposta da chamada só avisou que ele começou. */
  launched: boolean;
}

type ToolCallPart = Extract<UIMessage["parts"][number], { type: "tool-call" }>;
type ToolResultPart = Extract<UIMessage["parts"][number], { type: "tool-result" }>;

/** A resposta do `Agent` do Claude Code em segundo plano: só avisa que ele começou, com o id dele. */
const ASYNC_LAUNCH = /^\s*Async agent launched/;

/** `threads` (Codex) e `conversationIds` (Antigravity) nos argumentos, e o id na resposta do Claude Code em segundo plano. */
export function openedSessions(name: string, input: unknown, result: ToolResultPart | undefined): string[] {
  const args = (input && typeof input === "object" ? input : {}) as Record<string, unknown>;
  const ids = [args.threads, args.conversationIds].flatMap((value) => (Array.isArray(value) ? value : []));
  const launched = result && launch(name, result)?.agentId;
  return [...ids, launched].filter((id): id is string => typeof id === "string" && id !== "");
}

const TASK_RESULT = /<task-result id="([^"]+)"/g;
/** A resposta do `task` do Oh My Pi em segundo plano: sai na hora, com o nome que cada um ganhou. */
const SPAWNED = /^\s*Spawned\b/;

/**
 * Os nomes com que a CLI abriu os subagentes. O Oh My Pi muda o que já existe (`um` vira `um-2`), e só a resposta diz como
 * ficou; antes dela, valem os do pedido.
 */
export function openedNames(name: string, asked: string[], result: ToolResultPart | undefined): string[] {
  const text = name === "task" && typeof result?.content === "string" ? result.content : "";
  // Um só: "Spawned agent `um` (job `um`)."; vários: uma linha "- `um` (job `um`)" para cada.
  const jobs = SPAWNED.test(text) ? text.matchAll(/`([^`]+)` \(job `/g) : [];
  const given = [...jobs, ...text.matchAll(TASK_RESULT)].map((match) => match[1]!);
  return given.length > 0 ? [...new Set(given)] : asked;
}

/**
 * A resposta da chamada só confirma que o subagente começou, e o trabalho dele segue depois dela: sempre no
 * `spawn_agent` (Codex) e no `vibe_spawn` (Oh My Pi), e no `task` do Oh My Pi e no `Agent` do Claude Code em segundo plano.
 */
function launch(name: string, result: ToolResultPart): { agentId: string | null } | null {
  const text = typeof result.content === "string" ? result.content : "";
  if (name === "spawn_agent" || name === "vibe_spawn" || (name === "task" && SPAWNED.test(text))) return { agentId: null };
  if ((name === "Agent" || name === "Task") && ASYNC_LAUNCH.test(text)) {
    return { agentId: /agentId: ([\w-]+)/.exec(text)?.[1] ?? null };
  }
  return null;
}

/**
 * Lista os subagentes internos que a CLI abriu na conversa, na ordem em que apareceram.
 * Diferente das subtarefas delegadas pelo agent-vision (`TaskTree`), esses subagentes vivem dentro
 * da própria CLI e chegam como chamadas de ferramenta (`Agent`, `Task`, `spawn_agent`, `vibe_spawn`, `task`).
 *
 * O que só foi lançado acaba quando chega o relatório final com o nome dele, quando o id sai de `alive` (os
 * subagentes que a CLI diz ter em segundo plano agora) ou quando a conversa para.
 */
export function conversationSubagents(
  messages: ReadonlyArray<UIMessage>,
  running = false,
  alive?: ReadonlySet<string>,
): ConversationSubagent[] {
  const results = new Map<string, ToolResultPart>();
  const toolCounts = new Map<string, number>();
  // Onde está o último relatório final de cada agent, contando as partes da conversa: o nome pode ser usado de novo depois.
  const reports = new Map<string, number>();
  const names = new Map<string, string>();
  let position = 0;

  for (const message of messages) {
    if (message.role === "user") {
      for (const note of agentNotes(messageText(message)) ?? []) {
        if (note.kind === "message" && note.report) reports.set(note.from, position);
      }
    }
    const parents = metadataOf(message)?.parents;
    for (const part of message.parts) {
      position += 1;
      if (part.type === "tool-call") names.set(part.id, part.name);
      if (part.type === "tool-result") {
        results.set(part.toolCallId, part);
        // No Oh My Pi, quem espera com o `wait` recebe os relatórios na resposta dele.
        if (names.get(part.toolCallId) === "wait" && typeof part.content === "string") {
          for (const match of part.content.matchAll(TASK_RESULT)) reports.set(match[1]!, position);
        }
      } else if (part.type === "tool-call" && parents) {
        const parentId = parents[part.id];
        if (parentId && parentId !== part.id) {
          toolCounts.set(parentId, (toolCounts.get(parentId) ?? 0) + 1);
        }
      }
    }
  }

  const out: ConversationSubagent[] = [];
  position = 0;
  for (const message of messages) {
    for (const part of message.parts) {
      position += 1;
      if (part.type !== "tool-call") continue;
      const call: ToolCallPart = part;
      const parsed = agentToolCall(call.name, call.input);
      if (parsed?.kind !== "spawn") continue;

      const result = results.get(call.id);
      const launched = result && launch(call.name, result);
      const opened = openedNames(call.name, parsed.names, result);
      const at = position;
      const reported = opened.length > 0 && opened.every((name) => (reports.get(name) ?? -1) > at);
      const working = launched && running && !reported
        && (!launched.agentId || !alive || alive.has(launched.agentId));
      const status: SubagentStatus = result?.state === "error"
        ? "failed"
        : result && !working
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
        messageId: message.id,
        title,
        names: parsed.names,
        agentType: parsed.agentType,
        worker: parsed.worker,
        tools: toolCounts.get(call.id) ?? 0,
        status,
        sessions: openedSessions(call.name, call.input, result),
        opened,
        launched: !!launched,
      });
    }
  }
  return out;
}
