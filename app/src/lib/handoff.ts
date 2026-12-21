import { useSyncExternalStore } from "react";
import type { AgentKind } from "@/api";

/**
 * Pedido de "Continuar com outro agent" (ADR 0049): a sessão de uma CLI segue numa outra. Quem pede (o menu da
 * sessão, o da tarefa, o aviso de falha) só chama `openHandoff`; o `SessionActionHost` mostra o diálogo.
 */
export type HandoffRequest = { agent: AgentKind; sessionId: string; cwd: string };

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
