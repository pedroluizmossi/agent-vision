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

/** O caminho mais barato com um desvio só entre `a` e `b`, saindo e entrando por cima ou por baixo. `channels` são os vãos por onde ele pode descer. */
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

/**
 * O caminho quando um desvio só não basta: um chat aberto entre os dois, mais alto que eles, tem de ser contornado por cima ou por
 * baixo. Procura pelas linhas que passam rente a cada cartão. `null`: não há saída, porque um cartão está por cima do outro.
 */
function around(a: Box, b: Box, ax: number, bx: number, lane: number, shift: number, all: readonly Box[]): Point[] | null {
  const ends = (box: Box, x: number) => [[box.y + box.height, box.y + box.height + lane], [box.y, box.y - lane]].map(([edge, out]) => ({ edge: [x, edge!] as Point, out: [x, out!] as Point }))
    .filter(({ edge, out }) => !all.some((other) => hits(other, edge, out)));
  const [starts, goals] = [ends(a, ax), ends(b, bx)];
  if (!starts.length || !goals.length) return null;
  const line = (values: number[]) => [...new Set(values)].sort((one, other) => one - other);
  const xs = line([ax, bx, ...all.flatMap((box) => [box.x - GAP + shift, box.x + box.width + GAP + shift])]);
  const ys = line([...starts, ...goals].map(({ out }) => out[1]).concat(all.flatMap((box) => [box.y - lane, box.y + box.height + lane])));
  const columns = xs.length;
  const size = columns * ys.length;
  // De cada cruzamento, se o trecho até o da direita (0) e o de baixo (1) está fechado por um cartão.
  const closed = [new Uint8Array(size), new Uint8Array(size)] as const;
  for (const box of all) {
    for (let row = 0; row < ys.length; row += 1) for (let column = 0; column < columns; column += 1) {
      const from: Point = [xs[column]!, ys[row]!];
      if (from[0] >= box.x + box.width || from[1] >= box.y + box.height) continue;
      if (column + 1 < columns && hits(box, from, [xs[column + 1]!, from[1]])) closed[0][row * columns + column] = 1;
      if (row + 1 < ys.length && hits(box, from, [from[0], ys[row + 1]!])) closed[1][row * columns + column] = 1;
    }
  }
  const spot = ([x, y]: Point) => ys.indexOf(y) * columns + xs.indexOf(x);
  // Um estado por cruzamento e sentido (0 deitado, 1 em pé): mudar de sentido é um canto.
  const cost = new Float64Array(size * 2).fill(Infinity);
  const back = new Int32Array(size * 2).fill(-1);
  const queue: { state: number; cost: number }[] = [];
  const push = (state: number, next: number, from: number) => {
    if (next >= cost[state]!) return;
    cost[state] = next;
    back[state] = from;
    let at = queue.push({ state, cost: next }) - 1;
    while (at > 0 && queue[(at - 1) >> 1]!.cost > next) {
      queue[at] = queue[(at - 1) >> 1]!;
      at = (at - 1) >> 1;
    }
    queue[at] = { state, cost: next };
  };
  const pop = () => {
    const top = queue[0]!;
    const moved = queue.pop()!;
    if (queue.length) {
      let at = 0;
      for (;;) {
        let child = at * 2 + 1;
        if (child + 1 < queue.length && queue[child + 1]!.cost < queue[child]!.cost) child += 1;
        if (child >= queue.length || queue[child]!.cost >= moved.cost) break;
        queue[at] = queue[child]!;
        at = child;
      }
      queue[at] = moved;
    }
    return top;
  };
  for (const { out } of starts) push(spot(out) * 2 + 1, 0, -1);
  const arrivals = new Map(goals.map((goal) => [spot(goal.out) * 2 + 1, goal]));
  while (queue.length) {
    const { state, cost: paid } = pop();
    if (paid > cost[state]!) continue;
    const goal = arrivals.get(state);
    if (goal) {
      const path: Point[] = [goal.edge];
      let at = state;
      for (; at >= 0; at = back[at]!) path.push([xs[(at >> 1) % columns]!, ys[Math.floor((at >> 1) / columns)]!]);
      const first = path.at(-1)!;
      return corners([starts.find(({ out }) => out[0] === first[0] && out[1] === first[1])!.edge, ...path.reverse()]);
    }
    const [here, way] = [state >> 1, state & 1];
    push(here * 2 + (1 - way), paid + CORNER, state);
    const [column, row] = [here % columns, Math.floor(here / columns)];
    if (way === 0) {
      if (column + 1 < columns && !closed[0][here]) push((here + 1) * 2, paid + xs[column + 1]! - xs[column]!, state);
      if (column > 0 && !closed[0][here - 1]) push((here - 1) * 2, paid + xs[column]! - xs[column - 1]!, state);
    } else {
      if (row + 1 < ys.length && !closed[1][here]) push((here + columns) * 2 + 1, paid + ys[row + 1]! - ys[row]!, state);
      if (row > 0 && !closed[1][here - columns]) push((here - columns) * 2 + 1, paid + ys[row]! - ys[row - 1]!, state);
    }
  }
  return null;
}

/** Os pontos de um caminho do React Flow só com retas. */
export const pointsOf = (path: string): Point[] => [...path.matchAll(/(-?[\d.]+(?:e-?\d+)?)[ ,]+(-?[\d.]+(?:e-?\d+)?)/g)].map(([, x, y]) => [Number(x), Number(y)]);

/** Uma curva de Bézier (as pontas e os dois controles, na ordem do caminho) em retas curtas, para conferir por onde ela passa. */
export const alongCurve = ([a, b, c, d]: readonly Point[]): Point[] => Array.from({ length: 33 }, (_, i) => {
  const [t, u] = [i / 32, 1 - i / 32];
  const mix = (axis: 0 | 1) => u ** 3 * a![axis] + 3 * u * u * t * b![axis] + 3 * u * t * t * c![axis] + t ** 3 * d![axis];
  return [mix(0), mix(1)] as const;
});

/** Se algum trecho passa por dentro de um cartão. */
export const crosses = (points: readonly Point[], boxes: Iterable<Box>): boolean => {
  for (const box of boxes) for (let n = 1; n < points.length; n += 1) if (hits(box, points[n - 1]!, points[n]!)) return true;
  return false;
};

/** O último desenho: a tela se refaz por muito mais do que a posição dos cartões. */
let last: { key: string; routes: Route[] } | null = null;

/**
 * Uma linha por par de `pairs`: sai de cima ou de baixo de um cartão, corre deitada até um vão, desce por ele e entra no
 * outro. Vale a mais curta que não toca nenhum cartão; se todas tocam (cartões arrastados uns sobre os outros), a que toca menos.
 * `lines` são os trechos das linhas da árvore que a contagem não cobre. Com `middle`, a linha sai do meio do cartão, como a da árvore;
 * sem `label`, não leva texto.
 */
export function routeEdges(boxes: ReadonlyMap<string, Box>, pairs: readonly { from: string; to: string; label: number; middle?: boolean }[], avoid: readonly Box[] = [], lines: readonly Box[] = []): Route[] {
  if (pairs.length === 0) return [];
  const key = JSON.stringify([[...boxes], pairs, avoid, lines]);
  if (last?.key === key) return last.routes;
  const all = [...boxes.values(), ...avoid];
  const labels: Box[] = [];
  const routes = pairs.map(({ from, to, label, middle: centered }, i) => {
    const [a, b] = [boxes.get(from)!, boxes.get(to)!];
    // Linhas diferentes correm lado a lado, sem se cobrir.
    const lane = LANE + (i % 4) * STEP;
    const shift = ((i % 4) - 1.5) * 5;
    const middle = (box: Box) => box.x + box.width / 2;
    // Fora do meio do cartão, por onde passa a linha da árvore.
    const side = Math.sign(middle(b) - middle(a)) || 1;
    const port = (box: Box, way: number) => middle(box) + (centered ? 0 : way * (40 + (i % 4) * 14));
    const channels = all.flatMap((box) => [box.x - GAP + shift, box.x + box.width + GAP + shift]);
    const ends = [port(a, side), port(b, -side)] as const;
    const short = cheapest(a, b, ...ends, lane, channels, all);
    const points = crosses(short, all) ? around(a, b, ...ends, lane, shift, all) ?? short : short;
    if (!label) return { path: draw(points), label: { x: 0, y: 0 } };
    const spot = place(points, label, [...all, ...lines, ...labels]);
    labels.push({ x: spot.x - label / 2, y: spot.y - LABEL_HEIGHT / 2, width: label, height: LABEL_HEIGHT });
    return { path: draw(points), label: spot };
  });
  last = { key, routes };
  return routes;
}
