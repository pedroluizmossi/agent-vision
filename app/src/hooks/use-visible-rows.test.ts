import { expect, test } from "vitest";
import { visibleRange } from "./use-visible-rows";

test("monta só as linhas à vista, com folga, e em blocos", () => {
  expect(visibleRange(0, 560, 28, 1000)).toEqual([0, 36]);
  expect(visibleRange(28 * 500, 560, 28, 1000)).toEqual([480, 540]);
  // Rolar uma linha dentro do bloco não muda nada.
  expect(visibleRange(28 * 501, 560, 28, 1000)).toEqual([480, 540]);
});

test("não passa do começo nem do fim, com a lista ainda abaixo da tela ou já toda para trás", () => {
  expect(visibleRange(-300, 560, 28, 10)).toEqual([0, 10]);
  expect(visibleRange(-5000, 560, 28, 1000)).toEqual([0, 0]);
  expect(visibleRange(28 * 995, 560, 28, 1000)).toEqual([972, 1000]);
});
