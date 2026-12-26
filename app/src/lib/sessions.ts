import { useQuery } from "@tanstack/react-query";
import { ApiError, api, type AgentKind, type SessionStats } from "@/api";
import { useProjects } from "@/lib/daemon";
import { isRunning, useLatestJob, useStartJob } from "@/lib/jobs";
import { useUserSettings } from "@/lib/settings-context";
import { terminalsQuery } from "@/lib/terminals";
import { transcriptMessages } from "@/lib/transcript";

// Tipos gerados de `crates/core/src/sessions.rs` (ver `app/src/bindings/core.ts`).
import type { ConversationEvent, LocalSession, SessionList, SessionSearchHit } from "@/bindings/core";

export type { ConversationEvent, LocalSession, SessionList, SessionSearchHit };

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
    /** Está na lista: é uma sessão principal, que a CLI sabe retomar (a de um subagente não é). */
    main: listed !== undefined,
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

/** O que a sessão já tinha quando uma conversa do app a continuou. Não muda mais: fica fora do aviso `sessions_changed`. */
export function useEarlierConversation(origin: { agent: AgentKind; sessionId: string } | null, before: string, enabled: boolean) {
  return useQuery({
    queryKey: ["earlier-conversation", origin?.agent, origin?.sessionId, before],
    queryFn: async () => {
      const events = await api.sessionConversation(origin!.agent, origin!.sessionId);
      // A sessão retomada segue no mesmo histórico: o que veio depois já está na conversa.
      const limit = Date.parse(before);
      const next = events.findIndex((event) => event.ts != null && Date.parse(event.ts) >= limit);
      return transcriptMessages(timestampEvents(next < 0 ? events : events.slice(0, next), before))
        // Os ids saem da ordem no histórico: sem o prefixo, repetiriam os da conversa que vem embaixo.
        .map((message) => ({ ...message, id: `earlier-${message.id}` }));
    },
    enabled: enabled && origin !== null,
    staleTime: Infinity,
    retry: false,
  });
}

/**
 * Se a sessão ainda pode estar aberta fora daqui: num `terminal` do app, com um turno em andamento (`busy`) ou mexida há
 * pouco (`recent`). Responder junto faria duas CLIs escreverem na mesma sessão.
 */
export function useSessionElsewhere(session: LocalSession): "terminal" | "busy" | "recent" | null {
  const minutes = Number(useUserSettings().liveSessionMinutes);
  const active = useActiveSessions(minutes, { staleTime: 30_000 }).data?.find((s) => s.agent === session.agent && s.id === session.id);
  const terminals = useQuery(terminalsQuery).data;
  if (terminals?.some((term) => term.exit_code == null && term.agent === session.agent && term.session_id === session.id)) return "terminal";
  if (!active || active.phase === "ended") return null;
  return active.phase === "running" || active.phase === "background" ? "busy" : "recent";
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
export function useSessionSearch(q: string, project?: string) {
  const text = q.trim();
  const { data: projects = [] } = useProjects();
  return useQuery({
    queryKey: ["local-session-search", project, text, projects.map((p) => p.path).sort()],
    queryFn: ({ signal }) => project ? api.searchSessions(text, 30, signal, project) : api.searchSessions(text, 30, signal),
    enabled: text.length > 0 && projects.length > 0,
    placeholderData: (previous, query) => query?.queryKey[1] === project ? previous : undefined,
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

/**
 * Sessões cujo arquivo mudou nos últimos `minutes` minutos, relidas a cada 30 s. A lateral e o mural usam a
 * mesma chave: o relógio dos dois recomeça a cada leitura, então juntos não leem mais que um só. Quem fica
 * sempre na tela (a lateral) passa `staleTime`, para montar de novo não reler à toa.
 */
export function useActiveSessions(minutes = 5, { enabled = true, staleTime = 0 }: { enabled?: boolean; staleTime?: number } = {}) {
  return useQuery({
    queryKey: ["active-sessions", minutes],
    queryFn: () => api.activeSessions(minutes),
    refetchInterval: 30_000,
    enabled,
    staleTime,
    retry: false,
  });
}

/**
 * Pede ao daemon para reindexar as sessões agora, num job (`sessions.scan`). O fim dele revalida o que
 * depende das sessões (`lib/jobs.ts`); `running` diz se há uma varredura em andamento.
 */
export function useScanSessions() {
  const start = useStartJob(() => api.scanSessions());
  const latest = useLatestJob("sessions.scan", "");
  return { start, running: start.isPending || (latest !== undefined && isRunning(latest)), failed: start.isError || latest?.status === "failed" };
}
