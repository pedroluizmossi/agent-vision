import { expect, test } from "vitest";
import { groupOf, piecesOf, slotAt, type Stop } from "./tab-drag";

const slots = [{ left: 0, width: 100 }, { left: 102, width: 200 }, { left: 304, width: 60 }];

test("a aba troca com a vizinha quando a borda passa do meio dela, com qualquer largura", () => {
  expect(slotAt(slots, 0, 0)).toBe(0);
  expect(slotAt(slots, 0, 101)).toBe(0);
  expect(slotAt(slots, 0, 103)).toBe(1);
  expect(slotAt(slots, 0, 264)).toBe(2);
  // A larga nem chega a cobrir a estreita: basta a borda.
  expect(slotAt(slots, 1, 33)).toBe(2);
  expect(slotAt(slots, 1, -53)).toBe(0);
  expect(slotAt(slots, 2, -101)).toBe(2);
  expect(slotAt(slots, 2, -103)).toBe(1);
  expect(slotAt(slots, 2, -304)).toBe(0);
});

test("solta dentro do grupo a aba entra, solta fora ela sai, também na borda", () => {
  const chip = { chip: "g", collapsed: false, color: "" };
  // Uma solta, o grupo com uma aba só e outra solta.
  const stops: Stop[] = [{ tab: "x" }, chip, { tab: "a", group: "g" }, { tab: "z" }];
  // A de depois: puxada por cima do grupo entra; quase sem sair do lugar, não.
  expect([groupOf(stops, 3, 3, -4), groupOf(stops, 3, 3, -30), groupOf(stops, 3, 2, 0), groupOf(stops, 3, 1, 0)]).toEqual([undefined, "g", "g", undefined]);
  // A de antes: passou do nome, está dentro; passou da última aba, está fora.
  expect([groupOf(stops, 0, 1, 0), groupOf(stops, 0, 2, -20), groupOf(stops, 0, 2, 20)]).toEqual(["g", "g", undefined]);
  // A única do grupo sai para os dois lados.
  expect([groupOf(stops, 2, 2, 5), groupOf(stops, 2, 2, 30), groupOf(stops, 2, 1, 0), groupOf(stops, 2, 3, 0)]).toEqual(["g", undefined, undefined, undefined]);
});

test("o grupo anda como uma peça só, também recolhido, entre as abas soltas e os outros grupos", () => {
  const chip = (id: string, collapsed = false) => ({ chip: id, collapsed, color: "" });
  const stops: Stop[] = [{ tab: "x" }, chip("g"), { tab: "a", group: "g" }, { tab: "b", group: "g" }, chip("h", true), chip("i"), { tab: "c", group: "i" }, { tab: "z" }];
  expect(piecesOf(stops).map((piece) => piece.length)).toEqual([1, 3, 1, 2, 1]);
});
