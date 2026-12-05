import type { AgentKind, Autonomy } from "@/api";

/** Os níveis na ordem do poder, como o daemon os compara: `ask` fica entre `edit` e `full`. */
export const AUTONOMIES: readonly Autonomy[] = ["read_only", "edit", "ask", "full"];

/** Por que "Perguntar" não vale aqui; cada um tem o texto `autonomy.askBlocked.<motivo>`. */
export type AskBlock = "agent" | "subtask" | "terminal" | "scheduled" | "compare" | "live_off";

/**
 * Por que o nível `ask` (ADR 0028) não vale para este envio, ou `null`. Só para mostrar a opção desabilitada com o
 * motivo: quem decide é o daemon, que recusa o envio e diz por quê. `liveSessions` vem de `GET /api/system`
 * (`undefined` enquanto não chega: não bloqueia).
 */
export function askBlock(context: {
  agent: AgentKind;
  subtask?: boolean;
  terminal?: boolean;
  scheduled?: boolean;
  /** Os outros agents de uma comparação: todos recebem a mesma autonomia. */
  compareWith?: readonly AgentKind[];
  liveSessions?: number | null;
}): AskBlock | null {
  if (context.agent !== "claude_code") return "agent";
  if (context.subtask) return "subtask";
  if (context.terminal) return "terminal";
  if (context.scheduled) return "scheduled";
  if (context.compareWith?.some((agent) => agent !== "claude_code")) return "compare";
  if (context.liveSessions === 0) return "live_off";
  return null;
}

/**
 * O próximo modo do atalho do campo (como o Shift+Tab do Claude Code): Pode editar → Perguntar → Só leitura → Pode
 * editar. Total nunca entra no ciclo (ele tem aviso próprio no menu), e sai dele para Pode editar. Sem `askAllowed`,
 * Perguntar fica de fora.
 */
export function nextMode(current: Autonomy, askAllowed: boolean): Autonomy {
  const cycle: Autonomy[] = askAllowed ? ["edit", "ask", "read_only"] : ["edit", "read_only"];
  const at = cycle.indexOf(current);
  return at === -1 ? "edit" : cycle[(at + 1) % cycle.length]!;
}
