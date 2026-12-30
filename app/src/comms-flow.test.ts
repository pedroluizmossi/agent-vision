import { expect, test } from "vitest";
import type { CommsFlowCard } from "@/lib/comms";
import { chartPositions } from "./components/CommsFlow";

const card = (key: string, parent: string | null, depth: number): CommsFlowCard =>
  ({ key, parent, depth, node: null, name: key, count: 0, rounds: 0, ask: null, answer: null });

test("muitos filhos dobram em duas fileiras, e poucos ficam numa só", () => {
  const family = (n: number) => [card("pai", null, 0), ...Array.from({ length: n }, (_, i) => card(`f${i}`, "pai", 1))];
  const rows = (n: number) => {
    const at = chartPositions(family(n));
    return new Set([...at].filter(([key]) => key !== "pai").map(([, { y }]) => y)).size;
  };
  expect([rows(5), rows(12)]).toEqual([1, 2]);
  const spots = [...chartPositions(family(12)).values()].map(({ x, y }) => `${x}:${y}`);
  expect(new Set(spots).size).toBe(13);
});
