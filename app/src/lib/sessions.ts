import type { AgentKind } from "@/api";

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

function desktopSessionApi() {
  return (window as Window & {
    __TAURI__?: { core: { invoke<T>(command: string): Promise<T> } };
  }).__TAURI__?.core;
}

export const hasDesktopSessionApi = () => Boolean(desktopSessionApi());

export async function listSessions(): Promise<SessionList> {
  const api = desktopSessionApi();
  if (!api) throw new Error("O histórico local está disponível no app desktop.");
  return api.invoke<SessionList>("list_sessions");
}
