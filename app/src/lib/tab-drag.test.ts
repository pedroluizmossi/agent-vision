import { expect, test } from "vitest";
import { slotAt } from "./tab-drag";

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
