// O caminho das conversas de lado: em ângulo reto, pelos vãos entre os cartões, para a linha não passar por trás do
// texto de ninguém nem a contagem cobrir um cartão.

export interface Box { x: number; y: number; width: number; height: number }
type Point = readonly [x: number, y: number];

export interface Route {
  path: string;
  /** O meio da contagem, num trecho deitado. */
  label: { x: number; y: number };
}

/** A distância da primeira linha ao cartão, e entre uma linha e a seguinte. A da árvore passa mais longe, a 47. */
const LANE = 14;
const STEP = 8;
/** Metade do vão entre duas colunas: por ali descem as linhas. */
const GAP = 14;
const RADIUS = 8;
const LABEL_HEIGHT = 20;

const hits = (box: Box, [ax, ay]: Point, [bx, by]: Point) =>
  Math.max(ax, bx) > box.x && Math.min(ax, bx) < box.x + box.width && Math.max(ay, by) > box.y && Math.min(ay, by) < box.y + box.height;

const overlaps = (a: Box, b: Box) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/** Os cantos de verdade: sem pontos repetidos nem no meio de uma reta. */
const corners = (points: Point[]) => points.reduce<Point[]>((kept, point) => {
  const [a, b] = [kept.at(-2), kept.at(-1)];
  if (b && b[0] === point[0] && b[1] === point[1]) return kept;
  if (a && b && ((a[0] === b[0] && b[0] === point[0]) || (a[1] === b[1] && b[1] === point[1]))) kept.pop();
  return [...kept, point];
}, []);

const length = (points: readonly Point[]) => points.slice(1).reduce((sum, [x, y], i) => sum + Math.abs(x - points[i]![0]) + Math.abs(y - points[i]![1]), 0);

function draw(points: readonly Point[]): string {
  const parts = [`M${points[0]!.join(" ")}`];
  for (let i = 1; i < points.length - 1; i += 1) {
    const [a, b, c] = [points[i - 1]!, points[i]!, points[i + 1]!];
    const r = Math.min(RADIUS, length([a, b]) / 2, length([b, c]) / 2);
    const toward = ([x, y]: Point) => `${b[0] + Math.sign(x - b[0]) * r} ${b[1] + Math.sign(y - b[1]) * r}`;
    parts.push(`L${toward(a)}Q${b.join(" ")} ${toward(c)}`);
  }
  return [...parts, `L${points.at(-1)!.join(" ")}`].join("");
}

/** Onde a contagem cabe: no trecho deitado mais longo que a deixe longe dos cartões e das outras contagens. */
function place(points: readonly Point[], width: number, taken: readonly Box[]): Route["label"] {
  const flat = points.slice(1)
    .map((b, i) => [points[i]!, b] as const)
    .filter(([a, b]) => a[1] === b[1])
    .sort((a, b) => length(b) - length(a));
  const spots = flat.flatMap(([a, b]) => [0.5, 0.35, 0.65, 0.2, 0.8].map((at) => ({ x: a[0] + (b[0] - a[0]) * at, y: a[1] })));
  const free = (spot: Route["label"]) => {
    const box = { x: spot.x - width / 2, y: spot.y - LABEL_HEIGHT / 2, width, height: LABEL_HEIGHT };
    return !taken.some((other) => overlaps(other, box));
  };
  const [a, b] = [points[0]!, points.at(-1)!];
  return spots.find(free) ?? spots[0] ?? { x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2 };
}

/** O que custa tocar um cartão: mais do que qualquer volta. E cada canto, para a linha não dobrar à toa. */
const CROSSED = 100_000;
const CORNER = 20;

/** O caminho mais barato entre `a` e `b`, saindo e entrando por cima ou por baixo. `channels` são os vãos por onde ele pode descer. */
function cheapest(a: Box, b: Box, ax: number, bx: number, lane: number, channels: readonly number[], all: readonly Box[]): Point[] {
  const exits = (box: Box, x: number) => [[box.y + box.height, lane], [box.y, -lane]].map(([y, out]) => [[x, y!], [x, y! + out!]] as const);
  const detour = (x: number) => Math.abs(x - ax) + Math.abs(x - bx);
  // Do desvio menor ao maior: achado um caminho, os vãos mais longe já custam mais do que ele e ninguém os confere.
  const near = [...new Set(channels)].filter((x) => x !== ax && x !== bx).sort((one, other) => detour(one) - detour(other));
  let best: { points: Point[]; cost: number } | null = null;
  const consider = (points: Point[], base: number) => {
    let cost = base;
    for (let n = 1; n < points.length; n += 1) for (const box of all) {
      if (!hits(box, points[n - 1]!, points[n]!)) continue;
      cost += CROSSED;
      if (best && cost >= best.cost) return;
    }
    if (!best || cost < best.cost) best = { points, cost };
  };
  for (const [start, leave] of exits(a, ax)) {
    for (const [end, enter] of exits(b, bx)) {
      const path = (x: number) => corners([start, leave, [x, leave[1]], [x, enter[1]], enter, end]);
      for (const x of [ax, bx]) {
        const points = path(x);
        consider(points, length(points) + points.length * CORNER);
      }
      // O que qualquer vão paga nesta saída e nesta entrada: os cartões que os dois trechos fixos já tocam e a altura.
      const fixed = all.filter((box) => hits(box, start, leave) || hits(box, enter, end)).length * CROSSED
        + 2 * lane + Math.abs(leave[1] - enter[1]) + (leave[1] === enter[1] ? 4 : 6) * CORNER;
      for (const x of near) {
        if (fixed + detour(x) >= best!.cost) break;
        const points = path(x);
        consider(points, length(points) + points.length * CORNER);
      }
    }
  }
  return best!.points;
}

/** O último desenho: a tela se refaz por muito mais do que a posição dos cartões. */
let last: { key: string; routes: Route[] } | null = null;

/**
 * Uma linha por par de `pairs`: sai de cima ou de baixo de um cartão, corre deitada até um vão, desce por ele e entra no
 * outro. Vale a mais curta que não toca nenhum cartão; se todas tocam (cartões arrastados uns sobre os outros), a que toca menos.
 * `lines` são os trechos das linhas da árvore que a contagem não cobre.
 */
export function routeEdges(boxes: ReadonlyMap<string, Box>, pairs: readonly { from: string; to: string; label: number }[], avoid: readonly Box[] = [], lines: readonly Box[] = []): Route[] {
  if (pairs.length === 0) return [];
  const key = JSON.stringify([[...boxes], pairs, avoid, lines]);
  if (last?.key === key) return last.routes;
  const all = [...boxes.values(), ...avoid];
  const labels: Box[] = [];
  const routes = pairs.map(({ from, to, label }, i) => {
    const [a, b] = [boxes.get(from)!, boxes.get(to)!];
    // Linhas diferentes correm lado a lado, sem se cobrir.
    const lane = LANE + (i % 4) * STEP;
    const shift = ((i % 4) - 1.5) * 5;
    const middle = (box: Box) => box.x + box.width / 2;
    // Fora do meio do cartão, por onde passa a linha da árvore.
    const side = Math.sign(middle(b) - middle(a)) || 1;
    const port = (box: Box, way: number) => middle(box) + way * (40 + (i % 4) * 14);
    const channels = all.flatMap((box) => [box.x - GAP + shift, box.x + box.width + GAP + shift]);
    const points = cheapest(a, b, port(a, side), port(b, -side), lane, channels, all);
    const spot = place(points, label, [...all, ...lines, ...labels]);
    labels.push({ x: spot.x - label / 2, y: spot.y - LABEL_HEIGHT / 2, width: label, height: LABEL_HEIGHT });
    return { path: draw(points), label: spot };
  });
  last = { key, routes };
  return routes;
}
