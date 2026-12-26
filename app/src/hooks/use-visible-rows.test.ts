import { expect, test } from "vitest";
import { visibleRange } from "./use-visible-rows";

const rows = (heights: number[]) => heights.reduce<number[]>((tops, height) => [...tops, tops.at(-1)! + height], [0]);
const even = rows(Array(1000).fill(28));

test("monta só as linhas à vista, com folga, e em blocos", () => {
  expect(visibleRange(even, 0, 550)).toEqual([0, 36]);
  expect(visibleRange(even, 28 * 500, 550)).toEqual([480, 540]);
  // Rolar uma linha dentro do bloco não muda nada.
  expect(visibleRange(even, 28 * 501, 550)).toEqual([480, 540]);
});

test("com alturas diferentes, conta a altura de cada linha", () => {
  const tops = rows([...Array(20).fill(100), ...Array(100).fill(10)]);
  expect(visibleRange(tops, 0, 300)).toEqual([0, 24]);
  expect(visibleRange(tops, 2000, 300)).toEqual([0, 72]);
});

test("não passa do começo nem do fim, com a lista ainda abaixo da tela ou já toda para trás", () => {
  expect(visibleRange(rows(Array(10).fill(28)), -300, 550)).toEqual([0, 10]);
  expect(visibleRange(even, -5000, 550)).toEqual([0, 0]);
  expect(visibleRange(even, 28 * 995, 550)).toEqual([972, 1000]);
  expect(visibleRange([0], 0, 550)).toEqual([0, 0]);
});
