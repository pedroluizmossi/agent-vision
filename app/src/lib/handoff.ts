import { useSyncExternalStore } from "react";
import { isIdle, type AgentKind, type Task } from "@/api";

/**
 * Pedido de "Continuar com outro agent" (ADR 0049): a sessão de uma CLI segue numa outra. Quem pede (o menu da
 * sessão, o da tarefa, o aviso de falha) só chama `openHandoff`; o `SessionActionHost` mostra o diálogo.
 */
export type HandoffRequest = { agent: AgentKind; sessionId: string; cwd: string; /** A conversa deixou algo em segundo plano, que não para com a troca. */ background?: boolean };

type Moving = Pick<Task, "status" | "waiting" | "session_id" | "worktree">;

/** O turno acabou, e a conversa só está de pé pelo que o agent deixou em segundo plano. */
export const onlyBackground = (task: Pick<Task, "status" | "waiting">) => task.status === "running" && task.waiting === "background";

/** Por que a conversa não pode seguir com outro agent agora; `null`: pode. A outra CLI lê a sessão, e a de uma worktree não sai dela. */
export function handoffBlock(task: Moving): "working" | "session" | "worktree" | null {
  if (task.worktree) return "worktree";
  if (!isIdle(task.status) && !onlyBackground(task)) return "working";
  return task.session_id ? null : "session";
}

/** O pedido de troca de uma tarefa em que `handoffBlock` deixa. */
export const handoffOf = (task: Moving & Pick<Task, "agent" | "cwd">): HandoffRequest =>
  ({ agent: task.agent, sessionId: task.session_id!, cwd: task.cwd, background: onlyBackground(task) });

let current: HandoffRequest | undefined;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((listener) => listener());

export function openHandoff(request: HandoffRequest) {
  current = request;
  emit();
}

export function closeHandoff() {
  current = undefined;
  emit();
}

export function useHandoffRequest() {
  return useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => void listeners.delete(listener);
  }, () => current);
}

/** A tarefa que continua outra conversa: a CLI e a sessão de onde veio (`meta` gravado pelo daemon). */
export function handoffOrigin(meta: Record<string, string> | undefined): { agent: AgentKind; sessionId: string } | null {
  const agent = meta?.["handoff.agent"];
  const sessionId = meta?.["handoff.session"];
  if (!agent || !sessionId) return null;
  if (agent !== "claude_code" && agent !== "codex" && agent !== "omp" && agent !== "agy") return null;
  return { agent, sessionId };
}
