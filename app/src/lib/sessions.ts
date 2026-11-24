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
