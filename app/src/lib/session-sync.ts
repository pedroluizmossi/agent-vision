import type { QueryClient } from "@tanstack/react-query";
import type { SessionRef } from "@/api";
import { COMMS_KEY } from "@/lib/comms";

/** Consultas de uso agregado: pesadas e sem pressa, relidas no máximo a cada `SLOW_REFRESH_MS`. */
const SLOW_KEYS = ["session-stats", "usage", "usage-history", "hour-activity", "tool-usage"] as const;
export const SLOW_REFRESH_MS = 30_000;

const slow = new WeakMap<QueryClient, { last: number; timer?: ReturnType<typeof setTimeout> }>();

function invalidateSlow(qc: QueryClient) {
  const state = slow.get(qc) ?? { last: -Infinity };
  slow.set(qc, state);
  if (state.timer) return;
  const run = () => {
    state.timer = undefined;
    state.last = Date.now();
    for (const key of SLOW_KEYS) void qc.invalidateQueries({ queryKey: [key] });
    void qc.invalidateQueries({ queryKey: [COMMS_KEY, "pending"] });
  };
  const wait = state.last + SLOW_REFRESH_MS - Date.now();
  // Dentro da janela, guarda uma releitura para o fim dela: o último aviso nunca se perde.
  if (wait <= 0) run();
  else state.timer = setTimeout(run, wait);
}

/**
 * Aviso `sessions_changed` do WebSocket: relê a lista, as sessões ativas (mural) e, de cada sessão citada,
 * a conversa, os dados do índice, as estatísticas e a comunicação (também as da raiz, onde o uso de uma
 * sessão filha soma). O uso agregado vai com intervalo mínimo ([`SLOW_REFRESH_MS`]).
 */
export function invalidateSessions(qc: QueryClient, sessions: SessionRef[]) {
  void qc.invalidateQueries({ queryKey: ["local-sessions"] });
  void qc.invalidateQueries({ queryKey: ["active-sessions"] });
  const nodes = new Set<string>();
  for (const { agent, id, root } of sessions) {
    void qc.invalidateQueries({ queryKey: ["local-session-conversation", agent, id] });
    void qc.invalidateQueries({ queryKey: ["local-session-info", agent, id] });
    for (const node of root ? [id, root] : [id]) {
      void qc.invalidateQueries({ queryKey: ["session-stat", agent, node] });
      nodes.add(`session:${agent}:${node}`);
    }
  }
  // A árvore de uma sessão mostra as outras da mesma família: as árvores de sessão abertas releem todas.
  void qc.invalidateQueries({
    queryKey: [COMMS_KEY],
    predicate: (q) => {
      const [, kind, node] = q.queryKey as [string, string, string];
      return (kind === "view" && nodes.has(node)) || (kind === "tree" && String(node).startsWith("session:"))
        // A conversa troca mensagens com sessões e com outras conversas, e o aviso traz o id da sessão, não o dela.
        || String(node).startsWith("task:");
    },
  });
  invalidateSlow(qc);
}
