import { useEffect, useMemo } from "react";
import type { StreamChunk, UIMessage } from "@tanstack/ai";
import { useChat, type SubscribeConnectionAdapter } from "@tanstack/ai-react";
import { useQueryClient } from "@tanstack/react-query";
import { api, isTerminal, type Task, type TaskEvent, type TaskStatus } from "@/api";
import { upsertTask } from "@/lib/daemon";
import i18n from "@/lib/i18n";
import { eventsToMessages } from "@/lib/transcript";

const now = () => Date.now();

export function taskChatErrorKey(error?: Error) {
  if (error && "code" in error && (error.code === "task.status.cancelled" || error.code === "task.status.failed")) {
    return error.code;
  }
}

function lastUserText(messages: ReadonlyArray<UIMessage | { role: string }>): string {
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i] as UIMessage;
    if (m.role !== "user") continue;
    return (m.parts ?? [])
      .map((p) => (p.type === "text" ? p.content : ""))
      .join("")
      .trim();
  }
  return "";
}

// O transcript chega sempre por MESSAGES_SNAPSHOT, derivado dos eventos do daemon.
// O run do cliente só fecha quando a tarefa volta a parar depois de ter rodado.
export function createTaskConnection(taskId: string, onTask: (t: Task) => void) {
  const queue: StreamChunk[] = [];
  let wake: (() => void) | null = null;
  let pendingRun: string | null = null;
  let sawActive = false;

  const push = (chunk: StreamChunk) => {
    queue.push(chunk);
    wake?.();
  };

  const adapter: SubscribeConnectionAdapter = {
    async *subscribe(signal) {
      while (!signal?.aborted) {
        const next = queue.shift();
        if (next) {
          yield next;
          continue;
        }
        await new Promise<void>((resolve) => {
          wake = resolve;
          signal?.addEventListener("abort", () => resolve(), { once: true });
        });
      }
    },
    async send(messages, _data, _signal, ctx) {
      const text = lastUserText(messages);
      pendingRun = ctx.runId;
      sawActive = false;
      push({ type: "RUN_STARTED", runId: ctx.runId, threadId: taskId, timestamp: now() } as StreamChunk);
      try {
        onTask(await api.sendMessage(taskId, text));
      } catch (error) {
        pendingRun = null;
        const message = (error as Error).message;
        push({ type: "RUN_ERROR", runId: ctx.runId, message, timestamp: now() } as StreamChunk);
        throw error;
      }
    },
  };

  return {
    adapter,
    snapshot(messages: UIMessage[]) {
      push({ type: "MESSAGES_SNAPSHOT", messages, timestamp: now() } as unknown as StreamChunk);
    },
    status(status: TaskStatus, summary: string | null) {
      if (!pendingRun) return;
      if (!isTerminal(status)) {
        sawActive = true;
        return;
      }
      if (!sawActive) return;
      const runId = pendingRun;
      pendingRun = null;
      if (status === "completed") {
        push({ type: "RUN_FINISHED", runId, threadId: taskId, finishReason: "stop", timestamp: now() } as StreamChunk);
      } else {
        const code = status === "cancelled"
          ? "task.status.cancelled"
          : summary == null ? "task.status.failed" : undefined;
        const message = code ? i18n.t(code) : summary;
        push({ type: "RUN_ERROR", runId, message, code, timestamp: now() } as StreamChunk);
      }
    },
  };
}

export function useTaskChat(task: Task, events: TaskEvent[]) {
  const qc = useQueryClient();
  const connection = useMemo(
    () => createTaskConnection(task.id, (t) => upsertTask(qc, t)),
    [task.id, qc],
  );
  const chat = useChat({ connection: connection.adapter, threadId: task.id, live: true });

  const transcript = useMemo(() => eventsToMessages(task, events), [task, events]);
  useEffect(() => connection.snapshot(transcript), [connection, transcript]);
  useEffect(
    () => connection.status(task.status, task.summary),
    [connection, task.status, task.summary],
  );

  return chat;
}
