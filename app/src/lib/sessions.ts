import { useQuery } from "@tanstack/react-query";
import type { AgentKind, EventKind } from "@/api";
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
      const api = desktopSessionApi();
      if (!api || !session) throw new Error("Sessão não encontrada.");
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

function desktopSessionApi() {
  return (window as Window & {
    __TAURI__?: { core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> } };
  }).__TAURI__?.core;
}

export const hasDesktopSessionApi = () => Boolean(desktopSessionApi());

export function useLocalSessions() {
  return useQuery({
    queryKey: ["local-sessions"],
    queryFn: listSessions,
    enabled: hasDesktopSessionApi(),
    staleTime: 15_000,
  });
}

async function listSessions(): Promise<SessionList> {
  const api = desktopSessionApi();
  if (!api) throw new Error("O histórico local está disponível no app desktop.");
  return api.invoke<SessionList>("list_sessions");
}
