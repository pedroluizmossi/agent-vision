import { expect, test } from "vitest";
import { CARD, LEAD_CARD, layoutGraph, routePath, withoutImplied, type PlanBox, type PlanLink } from "./plan-layout";

const links = (text: string): PlanLink[] => text.split(" ").map((pair) => ({ source: pair[0]!, target: pair[1]! }));
/** `L` é o coordenador; a camada de cada um sai da ligação mais longa até ele. */
function boxesOf(all: readonly PlanLink[]): PlanBox[] {
  const depth = (id: string): number => Math.max(-1, ...all.filter((l) => l.target === id).map((l) => depth(l.source))) + 1;
  return [...new Set(all.flatMap((l) => [l.source, l.target]))].map((id) => ({ id, layer: depth(id), lead: id === "L" }));
}

type Point = [number, number];
/** Pontos ao longo do caminho que vai para o SVG. */
function sample(path: string): Point[] {
  const out: Point[] = [];
  let at: Point = [0, 0];
  for (const [, command, args] of path.matchAll(/([MLC]) ([^MLC]+)/g)) {
    const points = args!.trim().split(" ").map((p) => p.split(",").map(Number) as Point);
    if (command === "M") at = points[0]!;
    const [a, b, c] = command === "C" ? (points as [Point, Point, Point]) : [at, points[0]!, points[0]!];
    for (let i = 0; i <= 40; i++) {
      const t = i / 40, u = 1 - t;
      out.push(([0, 1] as const).map((k) => u ** 3 * at[k] + 3 * u * u * t * a[k] + 3 * u * t * t * b[k] + t ** 3 * c[k]) as Point);
    }
    at = c;
  }
  return out;
}

const cases = {
  "dependência que pula camadas": "LA AB BC CD LX XD",
  "várias linhas longas para o mesmo cartão": "LA LB LC LD AE EF FG BG CG DG",
  "linhas longas que se cruzam": "LA LB AC BC CD AE DE BF DF DG AG",
  "etapas depois do plano, com folhas em camadas diferentes": "LA LB LC AD DE EY BY CY YZ",
};

for (const [name, text] of Object.entries(cases)) for (const vertical of [false, true]) {
  test(`${name}: nenhuma linha cruza um cartão na ${vertical ? "vertical" : "horizontal"}`, () => {
    // Sem tirar as implícitas: o desenho tem de aguentar também as que sobrarem.
    const all = links(text);
    const boxes = boxesOf(all);
    const { positions, routes } = layoutGraph(boxes, all, vertical);
    const rects = boxes.map((box) => ({ ...positions.get(box.id)!, ...(box.lead ? LEAD_CARD : CARD), id: box.id }));
    for (const a of rects) for (const b of rects) {
      if (a.id < b.id) expect(a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
    }
    all.forEach(({ source, target }, i) => {
      const from = rects.find((r) => r.id === source)!;
      const points = sample(routePath(routes[i]!, vertical, vertical ? from.y + from.height : from.x + from.width));
      for (const r of rects) {
        const inside = points.filter(([x, y]) => x > r.x + 0.5 && x < r.x + r.width - 0.5 && y > r.y + 0.5 && y < r.y + r.height - 0.5);
        expect(inside, `${source}->${target} em ${r.id}`).toEqual([]);
      }
    });
    // Duas faixas da mesma camada nunca ficam juntas.
    const lanes = routes.flatMap((route) => route.slice(1, -1));
    for (const a of lanes) for (const b of lanes) if (a !== b && a.from === b.from) expect(Math.abs(a.cross - b.cross)).toBeGreaterThanOrEqual(18 - 1e-6);
  });
}

test("numa sequência, os cartões ficam alinhados e as linhas, retas", () => {
  const all = links("LA AB BC");
  for (const vertical of [false, true]) {
    const crosses = layoutGraph(boxesOf(all), all, vertical).routes.flat().map((lane) => lane.cross);
    expect(new Set(crosses.map((c) => Math.round(c * 100))).size).toBe(1);
  }
});

test("a ligação que outras já contam sai do desenho", () => {
  const kept = withoutImplied(links("AB BC AC CD AD BD EA ED")).map((l) => l.source + l.target);
  expect(kept).toEqual(["AB", "BC", "CD", "EA"]);
});
