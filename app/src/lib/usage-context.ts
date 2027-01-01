// Regras puras do bloco Contexto da tela Uso. O crescimento e a quebra de cada turno vêm prontos do daemon
// (`growth` e `break_reason`): aqui nada é recalculado.
import type { ContextGroup, ContextPart, ContextTurn } from "@/api";

export type ContextCap = { kind: "limit" | "window"; tokens: number };

/** Até onde a conversa pode ir: o limite de compactação ou, sem ele, a janela do modelo. */
export function contextCap(of: { limit: number | null; window: number | null }): ContextCap | null {
  if (of.limit != null) return { kind: "limit", tokens: of.limit };
  return of.window != null ? { kind: "window", tokens: of.window } : null;
}

/** Abaixo desta parte do limite, pôr a linha dele no gráfico achataria a conversa no chão. */
const CAP_IN_VIEW = 0.3;

/** O topo do gráfico e o limite do último turno. `inView`: a linha do limite cabe na escala. */
export function contextScale(turns: ContextTurn[]): { max: number; cap: ContextCap | null; inView: boolean } {
  const top = Math.max(1, ...turns.map((turn) => Math.max(turn.peak ?? 0, turn.end ?? 0)));
  const last = turns.at(-1);
  const cap = last ? contextCap(last) : null;
  const inView = cap != null && top >= cap.tokens * CAP_IN_VIEW;
  return { max: inView ? Math.max(top, cap.tokens) : top, cap, inView };
}

/** O turno se liga ao anterior no gráfico: só quando o daemon os comparou. */
export const joinsPrevious = (turns: ContextTurn[], index: number) =>
  index > 0 && turns[index]!.growth != null && turns[index - 1]!.end != null;

/** Turnos que ganham número no eixo: no máximo `slots`, de tamanho igual, a partir do primeiro. */
export function turnTicks(length: number, slots = 8): ReadonlySet<number> {
  const step = Math.max(1, Math.ceil(length / slots));
  return new Set(Array.from({ length: Math.ceil(length / step) }, (_, i) => i * step));
}

export type ContextShare = { kind: ContextPart; tokens: number; groups: ContextGroup[] };

/** A composição somada por tipo, do maior para o menor. */
export function contextShares(groups: ContextGroup[]): ContextShare[] {
  const shares = new Map<ContextPart, ContextShare>();
  for (const group of groups) {
    const share = shares.get(group.kind) ?? { kind: group.kind, tokens: 0, groups: [] };
    share.tokens += group.tokens;
    share.groups.push(group);
    shares.set(group.kind, share);
  }
  return [...shares.values()].sort((a, b) => b.tokens - a.tokens);
}
