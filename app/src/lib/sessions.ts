import i18next from "i18next";
import { useQuery } from "@tanstack/react-query";
import type { AgentKind, EventKind } from "@/api";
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

interface SessionList {
  sessions: LocalSession[];
  unreadable: number;
}

type ConversationEvent = Extract<EventKind, {
  type: "user_message" | "message" | "thinking" | "tool_call" | "tool_result";
}> & { ts: string | null };

function* timestampEvents(events: ConversationEvent[], fallback: string) {
  for (const [seq, event] of events.entries()) {
    yield { ...event, seq, ts: event.ts ?? fallback };
  }
}

export function useSessionConversation(session: LocalSession | undefined) {
  return useQuery({
    queryKey: ["local-session-conversation", session?.agent, session?.id, session?.updated_at_ms],
    queryFn: async () => {
      const api = tauriCore();
      if (!api || !session) throw new Error(i18next.t("error.sessionNotFound"));
      const events = await api.invoke<ConversationEvent[]>("read_session_conversation", {
        agent: session.agent,
        id: session.id,
      });
      return transcriptMessages(timestampEvents(events, new Date(session.updated_at_ms).toISOString()));
    },
    enabled: session !== undefined && hasDesktopSessionApi(),
    staleTime: Infinity,
    retry: false,
  });
}

export function tauriCore() {
  return (window as Window & {
    __TAURI__?: { core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> } };
  }).__TAURI__?.core;
}

export const hasDesktopSessionApi = () => Boolean(tauriCore());

// Só lê o histórico dos projetos cadastrados; sem projetos, não lê nada.
export function useLocalSessions(projects: string[]) {
  const paths = [...projects].sort();
  return useQuery({
    queryKey: ["local-sessions", paths],
    queryFn: () => listSessions(paths),
    enabled: hasDesktopSessionApi() && paths.length > 0,
    staleTime: 15_000,
  });
}

export function useProjectSessions() {
  const { data: projects = [] } = useProjects();
  return useLocalSessions(projects.map((p) => p.path));
}

async function listSessions(projects: string[]): Promise<SessionList> {
  const api = tauriCore();
  if (!api) throw new Error(i18next.t("error.desktopOnly"));
  return api.invoke<SessionList>("list_sessions", { projects });
}
