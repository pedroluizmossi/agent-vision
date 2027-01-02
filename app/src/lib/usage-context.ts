// Regras puras do contexto por turno, na tela Uso e na conversa. O crescimento e a quebra de cada turno vêm prontos do daemon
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

/** Por que um turno não diz o que ocupava o contexto. `null`: ele diz. `none`: nenhum turno acabou ainda. */
export function compositionGap(turn: ContextTurn | undefined, informs: boolean): "unsupported" | "none" | "old" | "silent" | null {
  if (turn?.groups?.length) return null;
  if (!informs) return "unsupported";
  if (!turn) return "none";
  return turn.reconstructed ? "old" : "silent";
}

/** O maior tempo entre o fim do turno e a resposta da CLI com a composição (`QUERY_TIMEOUT`, no daemon). */
const COMPOSITION_LIMIT_MS = 20_000;

/** O último turno acabou agora, e a composição dele ainda pode chegar. */
export const awaitsComposition = (turn: ContextTurn | undefined, now: number) =>
  !!turn && !turn.groups && !turn.reconstructed && now - Date.parse(turn.at) < COMPOSITION_LIMIT_MS;

/** Um lugar por número de turno, do primeiro ao último: o turno que o histórico não tem fica vazio, sem encurtar o eixo. */
export function turnSlots(turns: ContextTurn[]): (ContextTurn | null)[] {
  const first = turns[0]?.turn;
  if (first === undefined) return [];
  const slots = new Array<ContextTurn | null>(turns.at(-1)!.turn - first + 1).fill(null);
  for (const turn of turns) slots[turn.turn - first] = turn;
  return slots;
}

type Point = { at: number; tokens: number };

/**
 * O desenho da série: os trechos contínuos e as quedas das compactações. Só se ligam dois turnos que o daemon comparou. Na
 * compactação a linha sobe até o valor de antes, cai e recomeça no mesmo lugar; sem esse valor, só se interrompe.
 */
export function contextLines(slots: (ContextTurn | null)[]): { lines: Point[][]; drops: { at: number; from: number; to: number }[] } {
  const lines: Point[][] = [];
  const drops: { at: number; from: number; to: number }[] = [];
  let open: Point[] | null = null;
  const start = (at: number, tokens: number | null | undefined) => {
    open = tokens == null ? null : [{ at, tokens }];
    if (open) lines.push(open);
  };
  slots.forEach((turn, at) => {
    const end = turn?.end;
    const befores = turn?.compactions.flatMap(({ before }) => before ?? []) ?? [];
    if (befores.length > 0) {
      const from = Math.max(...befores);
      if (turn!.break_reason === "compacted") open?.push({ at, tokens: from });
      if (end != null) drops.push({ at, from, to: end });
      start(at, end);
    } else if (open && end != null && turn!.growth != null) {
      open.push({ at, tokens: end });
    } else {
      start(at, end);
    }
  });
  return { lines, drops };
}

/** Um salto em destaque cresceu pelo menos isto vezes o crescimento típico (a mediana dos turnos que cresceram). */
const JUMP = 1.8;

/** Os turnos que mais encheram o contexto, do maior para o menor. */
export function biggestJumps(turns: ContextTurn[], most = 3): ContextTurn[] {
  const growths = turns.flatMap(({ growth }) => (growth != null && growth > 0 ? [growth] : [])).sort((a, b) => a - b);
  if (!growths.length) return [];
  const middle = growths.length >> 1;
  const typical = growths.length % 2 ? growths[middle]! : (growths[middle - 1]! + growths[middle]!) / 2;
  return turns.filter((turn) => (turn.growth ?? 0) >= typical * JUMP).sort((a, b) => b.growth! - a.growth!).slice(0, most);
}

/** Marcas mais perto que esta parte da largura se encostariam: viram uma só. */
const MARK_GAP = 0.015;

/** As compactações na faixa de baixo do gráfico, do primeiro ao último lugar de cada marca. */
export function compactionMarks(slots: (ContextTurn | null)[]): { from: number; to: number }[] {
  const marks: { from: number; to: number }[] = [];
  slots.forEach((turn, at) => {
    if (!turn?.compactions.length) return;
    const last = marks.at(-1);
    if (last && (at - last.to) / slots.length < MARK_GAP) last.to = at;
    else marks.push({ from: at, to: at });
  });
  return marks;
}

const ROUND_STEPS = [1, 2, 4, 5, 10, 20, 25, 50, 100, 200, 250, 500];

/** Os números redondos entre as pontas do eixo, que já levam o primeiro e o último turno: os que cabem num painel estreito. */
export function roundTicks(first: number, last: number): number[] {
  const step = ROUND_STEPS.find((n) => last / n <= 4) ?? Math.ceil(last / 4);
  const place = (turn: number) => (turn - first + 0.5) / (last - first + 1);
  return Array.from({ length: Math.floor(last / step) }, (_, i) => (i + 1) * step).filter((turn) => place(turn) > 0.2 && place(turn) < 0.8);
}
