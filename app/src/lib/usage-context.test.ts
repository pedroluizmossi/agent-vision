import { expect, test } from "vitest";
import type { ContextTurn } from "@/api";
import { contextCap, contextScale, contextShares, joinsPrevious, turnTicks } from "./usage-context";

const turn = (over: Partial<ContextTurn>) => ({ turn: 1, peak: 100, end: 100, window: null, limit: null, growth: null, break_reason: null, ...over }) as ContextTurn;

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
