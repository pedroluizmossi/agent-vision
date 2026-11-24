import type { MessagePart, UIMessage } from "@tanstack/ai";
import type { EventKind, Task, TaskEvent } from "@/api";

export interface TurnOutcome {
  isError: boolean;
  costUsd: number | null;
  durationMs: number | null;
}

export type TechnicalLine = { seq: number; ts: string } & (
  | { kind: "stderr" | "raw" | "error"; text: string }
  | { kind: "session"; sessionId: string; model: string | null }
);

export interface TurnMetadata {
  outcome?: TurnOutcome;
  errors: string[];
  technical: TechnicalLine[];
  startedAt: string;
}

export type TranscriptMessage = UIMessage & { metadata?: { turn?: TurnMetadata } };

type ToolCallPart = Extract<MessagePart, { type: "tool-call" }>;
type ToolResultPart = Extract<MessagePart, { type: "tool-result" }>;
type TranscriptEvent = EventKind & { seq: number; ts: string };

// Tarefas anteriores aos turnos não têm `user_message`: a instrução inicial vem do prompt.
function withInitialPrompt(task: Task, events: TaskEvent[]): TaskEvent[] {
  if (events.some((e) => e.type === "user_message")) return events;
  const ts = events[0]?.ts ?? task.created_at;
  return [{ type: "user_message", text: task.prompt, task_id: task.id, seq: 0, ts }, ...events];
}

export function eventsToMessages(task: Task, events: TaskEvent[]): TranscriptMessage[] {
  return transcriptMessages(withInitialPrompt(task, events));
}

export function transcriptMessages(events: Iterable<TranscriptEvent>): TranscriptMessage[] {
  const messages: TranscriptMessage[] = [];
  let assistant: TranscriptMessage | null = null;
  let turn: TurnMetadata | null = null;
  const pendingWithoutId: ToolCallPart[] = [];

  const ensureAssistant = (e: TranscriptEvent) => {
    if (!assistant) {
      turn = { errors: [], technical: [], startedAt: e.ts };
      assistant = {
        id: `a-${e.seq}`,
        role: "assistant",
        parts: [],
        createdAt: new Date(e.ts),
        metadata: { turn },
      };
      messages.push(assistant);
    }
    return { message: assistant, meta: turn! };
  };

  for (const e of events) {
    switch (e.type) {
      case "user_message":
        assistant = null;
        turn = null;
        pendingWithoutId.length = 0;
        messages.push({
          id: `u-${e.seq}`,
          role: "user",
          parts: [{ type: "text", content: e.text }],
          createdAt: new Date(e.ts),
        });
        break;
      case "message":
        ensureAssistant(e).message.parts.push({ type: "text", content: e.text });
        break;
      case "thinking":
        ensureAssistant(e).message.parts.push({ type: "thinking", content: e.text });
        break;
      case "tool_call": {
        const part: ToolCallPart = {
          type: "tool-call",
          id: e.id ?? `call-${e.seq}`,
          name: e.name,
          arguments: JSON.stringify(e.input ?? {}),
          input: e.input,
          state: "input-complete",
        };
        ensureAssistant(e).message.parts.push(part);
        if (!e.id && e.name !== "file_change" && e.name !== "web_search") {
          pendingWithoutId.push(part);
        }
        break;
      }
      case "tool_result": {
        const toolCallId = e.id ?? pendingWithoutId.shift()?.id ?? `result-${e.seq}`;
        const part: ToolResultPart = {
          type: "tool-result",
          toolCallId,
          content: e.output,
          state: e.is_error ? "error" : "complete",
          ...(e.is_error ? { error: e.output } : {}),
        };
        ensureAssistant(e).message.parts.push(part);
        break;
      }
      case "result":
        ensureAssistant(e).meta.outcome = {
          isError: e.is_error,
          costUsd: e.cost_usd,
          durationMs: e.duration_ms,
        };
        break;
      case "error": {
        const { meta } = ensureAssistant(e);
        meta.errors.push(e.message);
        meta.technical.push({ seq: e.seq, ts: e.ts, kind: "error", text: e.message });
        break;
      }
      case "stderr":
      case "raw":
        ensureAssistant(e).meta.technical.push({
          seq: e.seq,
          ts: e.ts,
          kind: e.type,
          text: e.line,
        });
        break;
      case "session_started":
        ensureAssistant(e).meta.technical.push({
          seq: e.seq,
          ts: e.ts,
          kind: "session",
          sessionId: e.session_id,
          model: e.model,
        });
        break;
      case "status":
        break;
    }
  }
  return messages;
}

export function turnOf(message: UIMessage): TurnMetadata | undefined {
  return (message as TranscriptMessage).metadata?.turn;
}
