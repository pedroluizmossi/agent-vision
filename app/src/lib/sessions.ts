import { useQuery } from "@tanstack/react-query";
import { api, type AgentKind, type EventKind } from "@/api";
import { useProjects } from "@/lib/daemon";
import { transcriptMessages } from "@/lib/transcript";

export interface LocalSession {
  id: string;
  agent: AgentKind;
  title: string | null;
  cwd: string | null;
  updated_at_ms: number;
  archived: boolean;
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

// O daemon lê o histórico local das CLIs (só nos projetos cadastrados), no desktop e no navegador.
export function useSessionConversation(session: LocalSession | undefined) {
  return useQuery({
    queryKey: ["local-session-conversation", session?.agent, session?.id, session?.updated_at_ms],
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
