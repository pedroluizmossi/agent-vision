import type { TaskEvent } from "@/api";

type Of<T extends TaskEvent["type"]> = Extract<TaskEvent, { type: T }>;

/** Unidade de exibição da timeline: eventos crus agrupados no que faz sentido ler junto. */
export type TimelineItem =
  | { kind: "message"; key: string; event: Of<"message"> }
  | { kind: "thinking"; key: string; event: Of<"thinking"> }
  | { kind: "tool"; key: string; call: Of<"tool_call"> | null; result: Of<"tool_result"> | null }
  | { kind: "status"; key: string; event: Of<"status"> }
  | { kind: "result"; key: string; event: Of<"result"> }
  | { kind: "error"; key: string; event: Of<"error"> }
  | {
      kind: "technical";
      key: string;
      event: Of<"session_started"> | Of<"stderr"> | Of<"raw">;
    };

/**
 * Agrupa cada chamada de ferramenta com o seu resultado. Usa o `id` quando a CLI
 * fornece; sem id, liga o resultado à chamada pendente mais antiga.
 */
export function buildTimeline(events: TaskEvent[]): TimelineItem[] {
  const items: TimelineItem[] = [];
  const byId = new Map<string, Extract<TimelineItem, { kind: "tool" }>>();
  const pendingNoId: Extract<TimelineItem, { kind: "tool" }>[] = [];

  for (const e of events) {
    const key = String(e.seq);
    switch (e.type) {
      case "tool_call": {
        const item = { kind: "tool" as const, key, call: e, result: null };
        items.push(item);
        if (e.id) byId.set(e.id, item);
        else if (e.name !== "file_change" && e.name !== "web_search") pendingNoId.push(item);
        break;
      }
      case "tool_result": {
        const owner = e.id ? byId.get(e.id) : pendingNoId.shift();
        if (owner && !owner.result) owner.result = e;
        else items.push({ kind: "tool", key, call: null, result: e });
        break;
      }
      case "message":
      case "thinking":
      case "status":
      case "result":
      case "error":
        items.push({ kind: e.type, key, event: e } as TimelineItem);
        break;
      default:
        items.push({ kind: "technical", key, event: e });
    }
  }
  // O evento `result` já diz como terminou; o status final só repete a informação.
  const hasResult = items.some((i) => i.kind === "result");
  return items.filter(
    (i) =>
      !(
        hasResult &&
        i.kind === "status" &&
        (i.event.status === "completed" || i.event.status === "failed")
      ),
  );
}
