// O plano que o agent mantém enquanto trabalha (ADR 0030), montado da conversa: as chamadas `TaskCreate` e
// `TaskUpdate` do Claude Code (o número vem no resultado do `TaskCreate`), o `TodoWrite` de versões antigas e o
// evento `plan` do Codex, que traz a lista inteira. Vale a ordem em que aparecem.
import type { UIMessage } from "@tanstack/ai";
import type { PlanItem, PlanStatus } from "@/api";
import { metadataOf } from "@/lib/transcript";

const STATUSES: ReadonlySet<string> = new Set(["pending", "in_progress", "completed"]);
const asStatus = (v: unknown): PlanStatus | null => (typeof v === "string" && STATUSES.has(v) ? (v as PlanStatus) : null);
const text = (v: unknown): string | null => (typeof v === "string" && v.trim() ? v.trim() : null);

type Entry = PlanItem & { id?: string };

/** O plano mais recente da conversa, ou `null` se o agent não montou nenhum. */
export function planOf(messages: ReadonlyArray<UIMessage>): PlanItem[] | null {
  let plan: Entry[] | null = null;
  const creating = new Map<string, PlanItem>();
  for (const message of messages) {
    if (message.role !== "assistant") continue;
    for (const part of message.parts) {
      if (part.type === "tool-call") {
        const input = (part.input ?? {}) as Record<string, unknown>;
        if (part.name === "TodoWrite" && Array.isArray(input.todos)) {
          plan = input.todos.flatMap((raw) => {
            const todo = raw as Record<string, unknown>;
            const label = text(todo.content);
            return label ? [{ text: label, status: asStatus(todo.status) ?? "pending" }] : [];
          });
        } else if (part.name === "TaskCreate") {
          const label = text(input.subject);
          if (label) creating.set(part.id, { text: label, status: "pending" });
        } else if (part.name === "TaskUpdate" && plan) {
          const id = typeof input.taskId === "string" || typeof input.taskId === "number" ? String(input.taskId) : null;
          const at = plan.findIndex((item) => item.id === id);
          if (at < 0) continue;
          if (input.status === "deleted") {
            plan = plan.filter((_, i) => i !== at);
            continue;
          }
          const item = plan[at]!;
          plan = plan.with(at, { ...item, status: asStatus(input.status) ?? item.status, text: text(input.subject) ?? item.text });
        }
      } else if (part.type === "tool-result") {
        const created = creating.get(part.toolCallId);
        if (!created) continue;
        creating.delete(part.toolCallId);
        const id = /Task #(\w+) created/.exec(typeof part.content === "string" ? part.content : "")?.[1];
        if (id) plan = [...(plan ?? []), { ...created, id }];
      }
    }
    const snapshot = metadataOf(message)?.plan;
    if (snapshot) plan = snapshot.map((item) => ({ ...item }));
  }
  return plan && plan.length > 0 ? plan.map(({ text: label, status }) => ({ text: label, status })) : null;
}
