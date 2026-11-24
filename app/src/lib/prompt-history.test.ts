import { expect, test } from "vitest";
import { isFavorite, toggleFavorite } from "@/lib/prompt-history";

test("favoritos alternam ignorando espaços e maiúsculas", () => {
  expect(isFavorite(["Revise o PR"], "  revise  o pr ")).toBe(true);
  expect(toggleFavorite(["a"], " b ")).toEqual(["b", "a"]);
  expect(toggleFavorite(["Revise o PR", "a"], "revise o pr")).toEqual(["a"]);
  expect(toggleFavorite(["a"], "   ")).toEqual(["a"]);
});
