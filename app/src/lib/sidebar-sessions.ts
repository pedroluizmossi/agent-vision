import type { LocalSession } from "@/lib/sessions";

/** Sessões dentro da idade máxima (dias; 0 = todas), sem esconder a que está aberta. */
export function recentSessions(
  sessions: LocalSession[],
  maxAgeDays: number,
  now: number,
  keep?: { agent: string; id: string },
): { visible: LocalSession[]; hidden: number } {
  if (maxAgeDays <= 0) return { visible: sessions, hidden: 0 };
  const cutoff = now - maxAgeDays * 86_400_000;
  const visible = sessions.filter((s) => s.updated_at_ms >= cutoff || (keep && s.agent === keep.agent && s.id === keep.id));
  return { visible, hidden: sessions.length - visible.length };
}
