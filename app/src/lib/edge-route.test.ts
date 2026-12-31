import { expect, test } from "vitest";
import { routeEdges, type Box } from "./edge-route";

const card = (column: number, row: number): Box => ({ x: column * 292, y: row * 270, width: 264, height: 176 });
/** Os pontos do caminho, com as curvas pelos cantos. */
const points = (path: string) => [...path.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map(([, x, y]) => [Number(x), Number(y)] as const);
const crosses = (box: Box, path: string) => points(path).slice(1).some(([bx, by], i) => {
  const [ax, ay] = points(path)[i]!;
  return Math.max(ax, bx) > box.x && Math.min(ax, bx) < box.x + box.width && Math.max(ay, by) > box.y && Math.min(ay, by) < box.y + box.height;
});

test("a linha entre cartões distantes passa pelos vãos, e a contagem não cobre nenhum cartão", () => {
  const boxes = new Map([0, 1, 2, 3].flatMap((column) => [0, 1, 2].map((row) => [`${column}:${row}`, card(column, row)] as const)));
  const pairs = [["0:0", "3:2"], ["3:0", "0:2"], ["1:0", "1:2"], ["0:1", "1:1"], ["2:2", "0:0"]].map(([from, to]) => ({ from: from!, to: to!, label: 90 }));
  const routes = routeEdges(boxes, pairs);
  for (const { path, label } of routes) {
    for (const box of boxes.values()) {
      expect(crosses(box, path)).toBe(false);
      expect(label.x + 45 > box.x && label.x - 45 < box.x + box.width && label.y + 10 > box.y && label.y - 10 < box.y + box.height).toBe(false);
    }
  }
  // Duas contagens não ficam uma em cima da outra.
  for (const [i, a] of routes.entries()) for (const b of routes.slice(i + 1)) {
    expect(Math.abs(a.label.x - b.label.x) >= 90 || Math.abs(a.label.y - b.label.y) >= 20).toBe(true);
  }
});

test("com um cartão arrastado por cima do outro, a linha ainda existe", () => {
  const [route] = routeEdges(new Map([["a", card(0, 0)], ["b", { ...card(0, 0), x: 20 }]]), [{ from: "a", to: "b", label: 90 }]);
  expect(route!.path).toMatch(/^M[\d.-]+ [\d.-]+L/);
});
