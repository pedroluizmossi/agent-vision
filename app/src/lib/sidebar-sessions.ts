import type { ActiveSession, SessionStats } from "@/api";
import type { ActiveChild } from "@/bindings/core";
import { catalogName } from "@/lib/model-variants";
import { sessionKey, type LocalSession } from "@/lib/sessions";
import type { SessionDetails } from "@/lib/user-settings";

/** Estado de uma sessão viva, o que o hook da CLI informou. */
export type LivePhase = "running" | "background" | "waiting";

/** As sessões ativas por `agent:id`. */
export const liveSessions = (active: readonly ActiveSession[] | undefined): ReadonlyMap<string, ActiveSession> =>
  new Map((active ?? []).map((session) => [sessionKey(session.agent, session.id), session]));

/** Só vale o que o hook disse: sem `phase`, ou encerrada, a sessão não tem estado. */
export const livePhase = (session: Pick<ActiveSession, "phase"> | undefined): LivePhase | null =>
  session?.phase === "running" || session?.phase === "background" || session?.phase === "waiting" ? session.phase : null;

/** Subagents em segundo plano; sem a contagem, ao menos um, que é o que o estado diz. */
export const backgroundCount = (session: Pick<ActiveSession, "background_subagents"> | undefined): number =>
  Math.max(1, session?.background_subagents ?? 1);

const RANK: Record<LivePhase, number> = { running: 0, background: 1, waiting: 2 };
const REST = 3;

/**
 * Rodando, em segundo plano, aguardando e depois as demais por data. Entre as vivas vale o início da sessão, para o
 * cartão não trocar de lugar a cada linha de log.
 */
export function sortSessions(sessions: readonly LocalSession[], live: ReadonlyMap<string, ActiveSession>): LocalSession[] {
  return sessions
    .map((session) => {
      const active = live.get(sessionKey(session.agent, session.id));
      const phase = livePhase(active);
      return { session, rank: phase ? RANK[phase] : REST, started: active?.started_at ?? "" };
    })
    .sort((a, b) => a.rank - b.rank
      || (a.rank === REST
        ? b.session.updated_at_ms - a.session.updated_at_ms
        : b.started.localeCompare(a.started) || a.session.id.localeCompare(b.session.id)))
    .map(({ session }) => session);
}

/** Quantas das sessões estão em cada estado. */
export function countPhases(sessions: readonly LocalSession[], live: ReadonlyMap<string, ActiveSession>): Record<LivePhase, number> {
  const counts = { running: 0, background: 0, waiting: 0 };
  for (const session of sessions) {
    const phase = livePhase(live.get(sessionKey(session.agent, session.id)));
    if (phase) counts[phase]++;
  }
  return counts;
}

/** Rótulo curto de um modelo: o nome do catálogo, `claude-opus-5-5` como `Opus 5.5`, ou o id sem o provedor. */
export function modelLabel(id: string, catalog?: readonly { id: string; name: string; efforts?: string[] }[]): string {
  const name = catalogName(catalog, id);
  if (name) return name;
  const short = id.slice(id.lastIndexOf("/") + 1);
  const claude = /^claude-([a-z]+)-(\d{1,2})(?:-(\d{1,2}))?(?:-\d{8})?$/.exec(short);
  if (!claude) return short;
  const [, family, major, minor] = claude;
  return `${family![0]!.toUpperCase()}${family!.slice(1)} ${minor ? `${major}.${minor}` : major}`;
}

/** O que o cartão de uma sessão mostra além do de sempre. */
export interface SessionCard {
  phase: LivePhase | null;
  model: string | null;
  messages: number | null;
  /** Última linha da conversa, só rodando. */
  action: string | null;
  /** A dica com erros, tokens e duração. */
  stats: SessionStats | null;
}

/** O que mostrar em cada modo: `full` tudo, `state` só o estado, `compact` nada a mais. */
export function sessionCard(mode: SessionDetails, active: ActiveSession | undefined, stats: SessionStats | undefined): SessionCard {
  const phase = mode === "compact" ? null : livePhase(active);
  const full = mode === "full";
  const running = full && phase === "running";
  return {
    phase,
    model: (full && stats?.models[0]) || null,
    messages: full && stats && stats.messages > 0 ? stats.messages : null,
    action: (running && active?.recent?.at(-1)?.text.trim()) || null,
    stats: full && stats ? stats : null,
  };
}

/**
 * Os subagents que aparecem aninhados na sessão: só no modo `full` e com ela rodando ou em segundo plano. Na
 * ordem do início, para a linha não trocar de lugar a cada atividade.
 */
export function sessionSubagents(mode: SessionDetails, active: ActiveSession | undefined): ActiveChild[] {
  const phase = livePhase(active);
  if (mode !== "full" || (phase !== "running" && phase !== "background")) return [];
  return [...(active?.children ?? [])].sort((a, b) =>
    (a.started_at ?? "").localeCompare(b.started_at ?? "") || a.id.localeCompare(b.id));
}

/** Sessões dentro da idade máxima (dias; 0 = todas), sem esconder a que está aberta nem as vivas. */
export function recentSessions(
  sessions: LocalSession[],
  maxAgeDays: number,
  now: number,
  keep?: { agent: string; id: string },
  live: ReadonlyMap<string, ActiveSession> = new Map(),
): { visible: LocalSession[]; hidden: number } {
  if (maxAgeDays <= 0) return { visible: sessions, hidden: 0 };
  const cutoff = now - maxAgeDays * 86_400_000;
  const visible = sessions.filter((s) =>
    s.updated_at_ms >= cutoff ||
    (keep && s.agent === keep.agent && s.id === keep.id) ||
    livePhase(live.get(sessionKey(s.agent, s.id))));
  return { visible, hidden: sessions.length - visible.length };
}
