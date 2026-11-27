import { expect, test } from "vitest";
import { linkPath, visibleBox } from "./link-geometry";

const box = (left: number, top: number, right: number, bottom: number) => ({ left, top, right, bottom });

test("lado a lado, a linha sai da borda direita do item e chega na esquerda da tarefa", () => {
  const ends = linkPath(box(0, 0, 100, 40), box(300, 100, 400, 140));
  expect(ends.from).toEqual({ x: 100, y: 20 });
  expect(ends.to).toEqual({ x: 300, y: 120 });
  expect(ends.path).toBe("M 100 20 C 200 20, 200 120, 300 120");
});

test("um sobre o outro, a linha sai da base e chega no topo", () => {
  const ends = linkPath(box(0, 0, 100, 40), box(20, 300, 120, 340));
  expect(ends.from).toEqual({ x: 50, y: 40 });
  expect(ends.to).toEqual({ x: 70, y: 300 });
});

test("o cartão é recortado pelas áreas que rolam; rolado para fora, vira ponto na borda", () => {
  const column = box(0, 100, 200, 400);
  expect(visibleBox(box(10, 150, 190, 200), [column])).toEqual({ box: box(10, 150, 190, 200), hidden: false });
  expect(visibleBox(box(10, 380, 190, 430), [column])).toEqual({ box: box(10, 380, 190, 400), hidden: false });
  expect(visibleBox(box(10, 500, 190, 540), [column])).toEqual({ box: box(100, 400, 100, 400), hidden: true });
  expect(visibleBox(box(10, 20, 190, 60), [box(0, 0, 1000, 1000), column])).toEqual({ box: box(100, 100, 100, 100), hidden: true });
});
