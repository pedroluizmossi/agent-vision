import { expect, test } from "vitest";
import { USER_KEY } from "./comms";
import {
  BUILTIN_VIEWS, cardHeight, cardSize, CARD_FIELDS, columnPositions, DEFAULT_VIEW, fieldRows, readView, readViews, sameView, sidePositions, stateColumns, teamColumns,
} from "./live-view";

const card = (key: string, parent: string | null) => ({ key, parent });
const user = card(USER_KEY, null);
const cards = [user, card("a", USER_KEY), card("a1", "a"), card("a2", "a"), card("a11", "a1"), card("s", USER_KEY)];

test("o gravado por outra versão ou à mão não derruba a tela, e um campo novo entra no fim", () => {
  expect(readView(null)).toEqual(DEFAULT_VIEW);
  expect(readView({ arrange: "espiral", order: ["cost", "x", "cost"], hidden: "tudo", finished: false }))
    .toEqual({ ...DEFAULT_VIEW, order: ["cost", "ask", "now", "time", "diff"], finished: false });
  expect(readViews({ saved: [null, { id: "1" }, { id: "2", name: "Minha", view: { color: "team" } }] }).saved)
    .toEqual([{ id: "2", name: "Minha", view: { ...DEFAULT_VIEW, color: "team" } }]);
});

test("a ordem em que os campos foram escondidos não faz outra vista", () => {
  const view = { ...DEFAULT_VIEW, hidden: ["cost", "ask"] as (typeof CARD_FIELDS)[number][] };
  expect(sameView(view, { ...view, hidden: ["ask", "cost"] })).toBe(true);
  expect(sameView(view, { ...view, order: [...view.order].reverse() })).toBe(false);
  expect(cardSize({ ...DEFAULT_VIEW, hidden: ["diff", "cost"] })).toBe("medium");
  expect(cardSize(view)).toBeNull();
});

test("tempo e custo vizinhos dividem uma linha, e o cartão tem a altura do que mostra", () => {
  expect(fieldRows(DEFAULT_VIEW)).toEqual([["ask"], ["now"], ["time", "cost"], ["diff"]]);
  expect(fieldRows({ order: ["time", "ask", "cost", "now", "diff"], hidden: ["now"] })).toEqual([["time"], ["ask"], ["cost"], ["diff"]]);
  // A altura do cartão do Fluxo.
  expect(cardHeight(fieldRows(DEFAULT_VIEW))).toBe(176);
  expect(cardHeight(fieldRows(BUILTIN_VIEWS.screen))).toBeLessThan(80);
  expect(cardHeight([])).toBe(48);
});

const overlaps = (at: Map<string, { x: number; y: number }>, width: number, height: number) => {
  const spots = [...at.values()];
  return spots.some((a, i) => spots.slice(i + 1).some((b) => Math.abs(a.x - b.x) < width && Math.abs(a.y - b.y) < height));
};

test("para o lado, cada nível é uma coluna, o pai fica no meio dos seus e ninguém se sobrepõe", () => {
  const at = sidePositions(cards, () => 100, 300);
  expect(["user", "a", "a1", "a11"].map((key) => at.get(key === "user" ? USER_KEY : key)!.x)).toEqual([0, 300, 600, 900]);
  expect(at.get("a")!.y).toBe((at.get("a1")!.y + at.get("a2")!.y) / 2);
  expect(overlaps(at, 264, 100)).toBe(false);
  // Um pai mais alto que o único filho não invade a equipe de cima.
  const tall = sidePositions([user, card("x", USER_KEY), card("y", USER_KEY), card("y1", "y")], ({ key }) => (key === "y" ? 300 : 50), 300);
  expect(tall.get("y")!.y).toBeGreaterThanOrEqual(tall.get("x")!.y + 50);
});

test("por equipe, quem trabalha sozinho divide uma coluna; por estado, só aparece coluna com alguém", () => {
  const teams = teamColumns(cards, [card("z", null)]);
  expect(teams.map(({ id, cards }) => [id, cards.map(({ card, indent }) => `${card.key}:${indent}`).join(" ")]))
    .toEqual([["a", "a:0 a1:1 a11:2 a2:1"], ["solo", "s:0"], ["finished", "z:0"]]);
  const { at, labels } = columnPositions(teams, () => 100, 264);
  expect(overlaps(at, 264, 100)).toBe(false);
  expect(labels.map(({ id }) => id)).toEqual(["a", "solo", "finished"]);
  expect(at.has(USER_KEY)).toBe(false);
  expect(stateColumns(cards, ({ key }) => (key === "s" ? "you" : "running")).map(({ id, cards }) => [id, cards.length])).toEqual([["you", 1], ["running", 4]]);
});

test("com chats abertos, o cartão ganha espaço nos lados e embaixo em qualquer arranjo, e nenhum cobre outro", () => {
  const people = [card(USER_KEY, null), card("a", USER_KEY), card("a1", "a"), card("a11", "a1"), card("a2", "a"), card("b", USER_KEY), card("b1", "b"), card("c", USER_KEY)];
  for (const open of [["a"], ["a1", "b"], ["a11", "c"], ["a", "a1", "a2", "b", "b1", "c"]]) {
    const grow = (key: string) => (open.includes(key) ? { w: 500, h: 420 } : { w: 0, h: 0 });
    const height = ({ key }: { key: string }) => 100 + grow(key).h;
    const drawings = {
      right: sidePositions(people, height, 336, undefined, grow),
      team: columnPositions(teamColumns(people, []), height, 264, undefined, grow).at,
      state: columnPositions(stateColumns(people, ({ key }) => (key.startsWith("a") ? "running" : "done")), height, 264, undefined, grow).at,
    };
    for (const [name, at] of Object.entries(drawings)) {
      const boxes = [...at].map(([key, { x, y }]) => ({ key, x, y, right: x + 264 + grow(key).w, bottom: y + height({ key }) }));
      const over = boxes.flatMap((one, i) => boxes.slice(i + 1).filter((two) => one.x < two.right && two.x < one.right && one.y < two.bottom && two.y < one.bottom).map((two) => `${one.key}/${two.key}`));
      expect(over, `${name}: ${open.join("+")}`).toEqual([]);
    }
  }
});
