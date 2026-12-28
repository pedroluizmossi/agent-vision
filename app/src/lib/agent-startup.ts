import type { Task, TaskEvent } from "@/api";

export interface Startup {
  start: number;
  end: number | null;
}

// O Runner grava o pedido depois da fila e antes de abrir a sessão viva. O status running
// pode vir depois do initialize. Para CLIs sem session_started vale a primeira atividade.
export function agentStartup(task: Task, events: readonly TaskEvent[], streaming: boolean): Startup | null {
  if (task.turns !== 1 || task.status === "cancelled") return null;
  let start: number | null = null;
  for (const event of events) {
    switch (event.type) {
      case "terminal":
      case "cli_turn":
      case "panel_refused":
        return null;
      case "user_message":
      case "delivery":
      case "watched":
        if (start !== null) return null;
        start = Date.parse(event.ts);
        if (!Number.isFinite(start)) return null;
        break;
      case "result":
        if (event.is_error) return null;
        return start == null ? null : { start, end: Date.parse(event.ts) };
      case "session_started":
      case "message":
      case "thinking":
      case "partial":
      case "plan":
      case "tool_call":
      case "tool_result":
      case "permission_request":
        return start == null ? null : { start, end: Date.parse(event.ts) };
    }
  }
  if (start == null || streaming || task.retry || task.waiting === "permission" || task.waiting === "background"
    || (task.status !== "queued" && task.status !== "running")) return null;
  return { start, end: null };
}
