import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ApiError, api, type AgentKind, type EventKind, type SessionStats } from "@/api";
import { useProjects } from "@/lib/daemon";
import { transcriptMessages } from "@/lib/transcript";

export interface LocalSession {
  id: string;
  agent: AgentKind;
  title: string | null;
  cwd: string | null;
  updated_at_ms: number;
  archived: boolean;
  /** Tarefa do av dona da sessão (também nas sessões filhas dela); falta em daemon antigo. */
  task_id?: string | null;
}

export interface SessionList {
  sessions: LocalSession[];
  unreadable: number;
}

export type ConversationEvent = Extract<EventKind, {
  type: "user_message" | "message" | "thinking" | "tool_call" | "tool_result";
}> & { ts: string | null };

/** Sessão que casou com a busca; os trechos marcam o termo entre `\u0002` e `\u0003`. */
export interface SessionSearchHit {
  session: LocalSession;
  snippets: string[];
}

function* timestampEvents(events: ConversationEvent[], fallback: string) {
  for (const [seq, event] of events.entries()) {
    yield { ...event, seq, ts: event.ts ?? fallback };
  }
}

/**
 * Sessão para a tela da sessão: a da lista ou, para uma sessão filha (subagente, teammate, worker), que a
 * lista não mostra, a do índice do daemon (`GET /sessions/{agent}/{id}/info`).
 */
export function useLocalSession(agent: AgentKind, id: string) {
  const list = useProjectSessions();
  const listed = list.data?.sessions.find((s) => s.id === id && s.agent === agent);
  const indexed = useQuery({
    queryKey: ["local-session-info", agent, id],
    queryFn: () => api.sessionInfo(agent, id),
    enabled: !!list.data && !listed,
    staleTime: 15_000,
    retry: false,
  });
  return {
    session: listed ?? indexed.data,
    isLoading: list.isLoading || (!listed && indexed.isLoading && indexed.fetchStatus !== "idle"),
    isError: list.isError,
    list,
  };
}

// O daemon lê o histórico local das CLIs (só nos projetos cadastrados), no desktop e no navegador.
// A conversa não vence sozinha: o aviso `sessions_changed` do WebSocket a invalida (`invalidateSessions`)
// e, enquanto relê, a tela continua com a anterior.
export function useSessionConversation(session: LocalSession | undefined) {
  return useQuery({
    queryKey: ["local-session-conversation", session?.agent, session?.id],
    queryFn: async () => {
      const events = await api.sessionConversation(session!.agent, session!.id);
      return transcriptMessages(timestampEvents(events, new Date(session!.updated_at_ms).toISOString()));
    },
    enabled: session !== undefined,
    staleTime: Infinity,
    retry: false,
  });
}

export function tauriCore() {
  return (window as Window & {
    __TAURI__?: { core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> } };
  }).__TAURI__?.core;
}

// O daemon só lê o histórico dos projetos cadastrados; sem projetos, nem pergunta.
export function useProjectSessions() {
  const { data: projects = [] } = useProjects();
  return useQuery({
    queryKey: ["local-sessions", projects.map((p) => p.path).sort()],
    queryFn: api.sessions,
    enabled: projects.length > 0,
    staleTime: 15_000,
  });
}

// Busca nas sessões locais; como a lista, só faz sentido com projetos cadastrados.
export function useSessionSearch(q: string) {
  const text = q.trim();
  const { data: projects = [] } = useProjects();
  return useQuery({
    queryKey: ["local-session-search", text, projects.map((p) => p.path).sort()],
    queryFn: ({ signal }) => api.searchSessions(text, 30, signal),
    enabled: text.length > 0 && projects.length > 0,
    placeholderData: (previous) => previous,
    staleTime: 15_000,
  });
}

/** Chave de uma sessão nos mapas de estatísticas. */
export const sessionKey = (agent: string, id: string) => `${agent}:${id}`;

function statsMap(list: SessionStats[]) {
  return new Map(list.map((stats) => [sessionKey(stats.agent, stats.id), stats]));
}

/** Estatísticas de todas as sessões indexadas, num mapa por `agent:id` (uma consulta só para as listas). */
export function useSessionStatsMap() {
  const { data: projects = [] } = useProjects();
  return useQuery({
    queryKey: ["session-stats"],
    queryFn: api.sessionStats,
    select: statsMap,
    enabled: projects.length > 0,
    staleTime: 60_000,
    retry: false,
  });
}

/** Estatísticas de uma sessão; `null` quando ainda não foi indexada (404). */
export function useSessionStat(agent: AgentKind, id: string) {
  return useQuery({
    queryKey: ["session-stat", agent, id],
    queryFn: async () => {
      try {
        return await api.sessionStat(agent, id);
      } catch (error) {
        if (error instanceof ApiError && error.status === 404) return null;
        throw error;
      }
    },
    staleTime: 60_000,
    retry: false,
  });
}

/** Sessões cujo arquivo mudou nos últimos `minutes` minutos, relidas a cada 30 s. */
export function useActiveSessions(minutes = 5) {
  return useQuery({
    queryKey: ["active-sessions", minutes],
    queryFn: () => api.activeSessions(minutes),
    refetchInterval: 30_000,
    staleTime: 0,
    retry: false,
  });
}

/** Pede ao daemon para reindexar as sessões agora e revalida o que depende delas. */
export function useScanSessions() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.scanSessions,
    onSuccess: () => {
      for (const key of ["usage", "hour-activity", "tool-usage", "session-stats", "session-stat", "local-sessions", "active-sessions", "comms"]) {
        void qc.invalidateQueries({ queryKey: [key] });
      }
    },
  });
}
