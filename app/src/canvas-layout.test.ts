import { expect, test } from "vitest";
import type { CommsFlowCard } from "@/lib/comms";
import { canvasPositions } from "@/lib/live-board";
import type { Grow } from "@/lib/live-chats";
import { CARD, chartPositions, COLUMN, HEIGHT, ROW_GAP } from "./components/CommsFlow";

const ROW = HEIGHT + ROW_GAP;

const card = (key: string, parent: string | null, depth: number): CommsFlowCard =>
  ({ key, parent, depth, node: null, name: key, count: 0, rounds: 0, ask: null, answer: null });
const growing = (...open: string[]): Grow => (key) => (open.includes(key) ? { w: 136, h: 344 } : { w: 0, h: 0 });

/** O usuário, uma equipe com dois níveis, uma tarefa sozinha e uma equipe de oito, que dobra em duas fileiras. */
const CARDS = [
  card("user", null, 0),
  card("a", "user", 1), card("a1", "a", 2), card("a11", "a1", 3), card("a2", "a", 2),
  card("b", "user", 1), card("b1", "b", 2),
  card("c", "user", 1), ...Array.from({ length: 8 }, (_, i) => card(`c${i}`, "c", 2)),
];

const boxes = (grow: Grow) => [...chartPositions(CARDS, grow)].map(([key, { x, y }]) =>
  ({ key, x, y, right: x + CARD + grow(key).w, bottom: y + (key === "user" ? 48 : HEIGHT + grow(key).h) }));

const overlaps = (grow: Grow) => {
  const all = boxes(grow);
  return all.flatMap((a, i) => all.slice(i + 1).filter((b) => a.x < b.right && b.x < a.right && a.y < b.bottom && b.y < a.bottom).map((b) => `${a.key}/${b.key}`));
};

test("sem chat aberto, o desenho é o de sempre: colunas e fileiras iguais", () => {
  const at = chartPositions(CARDS);
  expect(["user", "a", "a1", "a11", "b", "b1"].map((key) => at.get(key)!.y)).toEqual([0, 142, 412, 682, 142, 412]);
  expect(["a1", "a2", "a", "b", "c0", "c1", "c4"].map((key) => at.get(key)!.x / COLUMN)).toEqual([0, 1, 0.5, 2, 3, 4, 3.5]);
  expect(at.get("c4")!.y - at.get("c0")!.y).toBe(ROW);
});

test("com qualquer combinação de chats abertos, nenhum cartão cobre outro", () => {
  const keys = CARDS.map(({ key }) => key).filter((key) => key !== "user");
  const sets = [...keys.map((key) => [key]), ["a", "a1"], ["b", "b1"], ["c0", "c4", "c5"], keys];
  for (const open of sets) expect(overlaps(growing(...open)), open.join("+")).toEqual([]);
  // Um pai bem mais largo que o filho não invade o vizinho.
  expect(overlaps((key) => (key === "b" ? { w: 900, h: 0 } : { w: 0, h: 0 }))).toEqual([]);
});

test("quem está embaixo do chat aberto desce o que ele cresceu, e as outras equipes ficam na altura delas", () => {
  const [before, after] = [chartPositions(CARDS), chartPositions(CARDS, growing("a"))];
  const down = (key: string) => after.get(key)!.y - before.get(key)!.y;
  expect(["a", "a1", "a11", "b1", "c0"].map(down)).toEqual([0, 344, 344, 0, 0]);
});

test("a fileira do que terminou agora fica embaixo do maior e abre espaço para os chats dela", () => {
  const zone = [{ key: "z1" }, { key: "z2" }];
  const place = (grow?: Grow) => canvasPositions(chartPositions(CARDS, grow), zone, COLUMN, ROW, grow).at;
  const [before, after] = [place(), place(growing("a11", "z1"))];
  expect(after.get("z1")!.y).toBeGreaterThanOrEqual(682 + HEIGHT + 344);
  expect(after.get("z2")!.x - after.get("z1")!.x).toBe(before.get("z2")!.x - before.get("z1")!.x + 136);
});
