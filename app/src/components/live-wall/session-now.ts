import type { TFunction } from "i18next";
import type { ActiveSession } from "@/api";
import { backgroundCount } from "@/lib/sidebar-sessions";

/** O que uma sessão do terminal faz agora: a espera, quantos subagents seguem em segundo plano ou a última coisa que fez. */
export function sessionNow(session: ActiveSession, t: TFunction): string {
  if (session.phase === "waiting") return t("live.sessionPhase.waiting");
  if (session.phase === "background") return t("live.sessionPhase.background", { count: backgroundCount(session) });
  return session.recent?.at(-1)?.text ?? t("live.noLines");
}
