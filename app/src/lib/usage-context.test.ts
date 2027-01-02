import { expect, test } from "vitest";
import type { ContextTurn } from "@/api";
import {
  awaitsComposition, biggestJumps, compactionMarks, compositionGap, contextCap, contextLines, contextScale, contextShares, joinsPrevious, roundTicks, turnSlots, turnTicks,
} from "./usage-context";

const turn = (over: Partial<ContextTurn>) => ({
  turn: 1, at: "2027-01-01T12:00:00Z", peak: 100, end: 100, window: null, limit: null, growth: null, break_reason: null, compactions: [], groups: null, reconstructed: false, ...over,
}) as ContextTurn;

test("o limite de compactação vale antes da janela, e sem os dois não há teto", () => {
  expect(contextCap({ limit: 600, window: 1000 })).toEqual({ kind: "limit", tokens: 600 });
  expect(contextCap({ limit: null, window: 1000 })).toEqual({ kind: "window", tokens: 1000 });
  expect(contextCap({ limit: null, window: null })).toBeNull();
});

test("a linha do limite só entra na escala quando não achata a conversa", () => {
  expect(contextScale([turn({ peak: 500, limit: 1000 })])).toMatchObject({ max: 1000, inView: true });
  expect(contextScale([turn({ peak: 50, end: 50, limit: 1000 })])).toMatchObject({ max: 50, inView: false, cap: { tokens: 1000 } });
  // Passou do limite: o topo é o pico.
  expect(contextScale([turn({ peak: 1200, limit: 1000 })]).max).toBe(1200);
});

test("só se liga ao anterior o turno que o daemon comparou", () => {
  const turns = [turn({}), turn({ turn: 2, growth: 0 }), turn({ turn: 3, end: 20, break_reason: "compacted" })];
  expect(turns.map((_, i) => joinsPrevious(turns, i))).toEqual([false, true, false]);
});

test("com muitos turnos o eixo mostra poucos números", () => {
  expect([...turnTicks(3)]).toEqual([0, 1, 2]);
  expect(turnTicks(250).size).toBeLessThanOrEqual(8);
});

test("a composição soma por tipo e vai do maior para o menor", () => {
  const shares = contextShares([
    { kind: "mcp", name: "MCP tools", tokens: 5 }, { kind: "messages", name: "Messages", tokens: 9 }, { kind: "mcp", name: "MCP instructions", tokens: 7 },
  ]);
  expect(shares.map((s) => [s.kind, s.tokens, s.groups.length])).toEqual([["mcp", 12, 2], ["messages", 9, 1]]);
});

/** Turnos seguidos com estes fins, comparados como o daemon compara. */
const series = (...ends: number[]) => ends.map((end, i) => turn({ turn: i + 1, end, peak: end, ...(i ? { growth: end - ends[i - 1]! } : { break_reason: "first" }) }));

test("o turno que o histórico não tem ocupa o lugar dele e interrompe a linha, sem virar zero", () => {
  const turns = [turn({ turn: 1, end: 10 }), turn({ turn: 2, end: 20, growth: 10 }), turn({ turn: 4, end: 40, break_reason: "gap" }), turn({ turn: 5, end: 50, growth: 10 })];
  const slots = turnSlots(turns);
  expect(slots.map((slot) => slot?.turn ?? null)).toEqual([1, 2, null, 4, 5]);
  expect(contextLines(slots)).toEqual({ lines: [[{ at: 0, tokens: 10 }, { at: 1, tokens: 20 }], [{ at: 3, tokens: 40 }, { at: 4, tokens: 50 }]], drops: [] });
  // Com a linha no histórico e sem a medida do fim, é a mesma coisa.
  const unmeasured = [turn({ turn: 1, end: 10 }), turn({ turn: 2, end: null, peak: null, break_reason: "gap" }), turn({ turn: 3, end: 30, break_reason: "gap" })];
  expect(contextLines(turnSlots(unmeasured)).lines).toEqual([[{ at: 0, tokens: 10 }], [{ at: 2, tokens: 30 }]]);
  expect(turnSlots([])).toEqual([]);
});

test("a compactação sobe até o valor de antes e cai no mesmo turno; sem ele, só interrompe", () => {
  const compacted = (before: number | null, after: number | null) => [
    turn({ turn: 1, end: 80 }), turn({ turn: 2, end: 25, break_reason: "compacted", compactions: [{ before, after }] }), turn({ turn: 3, end: 35, growth: 10 }),
  ];
  expect(contextLines(turnSlots(compacted(90, 20)))).toEqual({
    lines: [[{ at: 0, tokens: 80 }, { at: 1, tokens: 90 }], [{ at: 1, tokens: 25 }, { at: 2, tokens: 35 }]], drops: [{ at: 1, from: 90, to: 25 }],
  });
  expect(contextLines(turnSlots(compacted(null, 20)))).toEqual({
    lines: [[{ at: 0, tokens: 80 }], [{ at: 1, tokens: 25 }, { at: 2, tokens: 35 }]], drops: [],
  });
  // Noutra sessão da CLI, o valor de antes não continua a linha.
  const moved = compacted(90, 20);
  moved[1]!.break_reason = "session";
  expect(contextLines(turnSlots(moved)).lines[0]).toEqual([{ at: 0, tokens: 80 }]);
});

test("compactações que se encostariam viram uma marca; num gráfico curto, cada uma tem a sua", () => {
  const at = (length: number, ...turns: number[]) =>
    compactionMarks(Array.from({ length }, (_, i) => turn({ turn: i + 1, compactions: turns.includes(i) ? [{ before: 1, after: 1 }] : [] })));
  expect(at(300, 10, 11, 12, 40)).toEqual([{ from: 10, to: 12 }, { from: 40, to: 40 }]);
  expect(at(12, 3, 4)).toEqual([{ from: 3, to: 3 }, { from: 4, to: 4 }]);
});

test("os saltos são os que passam de 1,8 vez o crescimento típico, até três, do maior para o menor", () => {
  const ends = [0, 10, 20, 50, 60, 70, 110, 120, 145, 155, 205, 215, 225];
  expect(biggestJumps(series(...ends)).map((t) => [t.turn, t.growth])).toEqual([[11, 50], [7, 40], [4, 30]]);
  expect(biggestJumps(series(0, 10, 20, 30))).toEqual([]);
  expect(biggestJumps([turn({})])).toEqual([]);
});

test("o eixo leva poucos números redondos, longe das pontas", () => {
  expect([roundTicks(1, 3), roundTicks(1, 12), roundTicks(1, 24), roundTicks(1, 38), roundTicks(1, 96), roundTicks(1, 300)])
    .toEqual([[2], [4, 8], [10], [10, 20, 30], [25, 50, 75], [100, 200]]);
});

test("sem a composição, o motivo depende da CLI e do turno", () => {
  const groups = [{ kind: "messages" as const, name: "Messages", tokens: 1 }];
  expect(compositionGap(turn({ groups }), true)).toBeNull();
  expect(compositionGap(turn({ reconstructed: true }), false)).toBe("unsupported");
  expect(compositionGap(undefined, true)).toBe("none");
  expect(compositionGap(turn({ reconstructed: true }), true)).toBe("old");
  expect(compositionGap(turn({}), true)).toBe("silent");
});

test("a composição que falta só é esperada logo depois do turno", () => {
  const end = Date.parse("2027-01-01T12:00:00Z");
  expect(awaitsComposition(turn({}), end + 5_000)).toBe(true);
  expect(awaitsComposition(turn({}), end + 20_000)).toBe(false);
  expect(awaitsComposition(turn({ reconstructed: true }), end)).toBe(false);
  expect(awaitsComposition(undefined, end)).toBe(false);
});
