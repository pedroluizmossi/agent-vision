import type { TaskEvent } from "@/api";
import { toolSummary } from "@/lib/format";

export type LiveLine = { seq: number; kind: "user" | "agent" | "tool" | "error" | "result" | "thinking"; text: string };

/** Linhas curtas para o mural: o que a tarefa disse e fez por último, sem saídas longas. */
export function liveLines(events: TaskEvent[], limit = 12): LiveLine[] {
  const lines: LiveLine[] = [];
  for (const e of events) {
    const clip = (text: string) => text.replace(/\s+/g, " ").trim().slice(0, 240);
    if (e.type === "user_message") lines.push({ seq: e.seq, kind: "user", text: clip(e.text) });
    else if (e.type === "message") lines.push({ seq: e.seq, kind: "agent", text: clip(e.text) });
    else if (e.type === "thinking") lines.push({ seq: e.seq, kind: "thinking", text: clip(e.text) });
    else if (e.type === "tool_call") lines.push({ seq: e.seq, kind: "tool", text: clip(`${e.name} ${toolSummary(e.input)}`) });
    else if (e.type === "tool_result" && e.is_error) lines.push({ seq: e.seq, kind: "error", text: clip(e.output) });
    else if (e.type === "error") lines.push({ seq: e.seq, kind: "error", text: clip(e.message) });
    else if (e.type === "result" && e.text) lines.push({ seq: e.seq, kind: "result", text: clip(e.text) });
  }
  return lines.filter((l) => l.text).slice(-limit);
}

/** Minutos inteiros desde `iso` (0 para datas futuras ou inválidas). */
export function minutesSince(iso: string, now: number): number {
  const at = Date.parse(iso);
  return Number.isFinite(at) ? Math.max(0, Math.floor((now - at) / 60_000)) : 0;
}
