/**
 * O lugar dos cartões e o caminho das linhas do mapa de um plano. É um layout em camadas: cada entrega fica na camada seguinte à da
 * última de que depende. Uma linha que pula camadas reserva uma faixa em cada uma que atravessa, como se fosse um cartão fino: por
 * isso ela nunca passa por cima de um cartão, e duas linhas longas nunca correm uma sobre a outra.
 *
 * Aqui só há números: `main` é o sentido do plano (para a direita ou, na vertical, para baixo) e `cross`, o outro.
 */

/** O tamanho reservado para um cartão, com todas as linhas que ele pode ter. */
export const CARD = { width: 244, height: 136 };
export const LEAD_CARD = { width: 264, height: 152 };
/** Na horizontal, a altura em que as linhas entram e saem: fixa, porque a do cartão muda com o texto e deixaria degraus. */
export const PORT_TOP = 44;

/** Espaço entre as camadas (onde as linhas mudam de faixa), entre cartões vizinhos e em volta de uma faixa. */
const LAYER_GAP = { horizontal: 84, vertical: 64 };
const CARD_GAP = { horizontal: 20, vertical: 36 };
const LANE_GAP = 18;
const SWEEPS = 12;

export interface PlanLink {
  source: string;
  target: string;
}

export interface PlanBox {
  id: string;
  layer: number;
  /** O coordenador, que é maior. */
  lead?: boolean;
}

/** Um trecho reto: a faixa de uma camada, de `from` a `to` no sentido do plano. Entre dois trechos a linha faz a curva. */
export interface Lane {
  from: number;
  to: number;
  cross: number;
}

export interface PlanLayout {
  /** O canto de cima à esquerda de cada cartão. */
  positions: Map<string, { x: number; y: number }>;
  /** Os trechos de cada linha, na ordem de `links`: o do cartão de origem, as faixas e o do destino. */
  routes: Lane[][];
}

/** Sem as ligações que outras já contam: com A→B→C, a A→C não acrescenta nada ao desenho. */
export function withoutImplied<T extends PlanLink>(links: readonly T[]): T[] {
  const next = new Map<string, string[]>();
  for (const { source, target } of links) next.set(source, [...(next.get(source) ?? []), target]);
  const goesAround = (from: string, to: string) => {
    const seen = new Set<string>([from]);
    const queue = (next.get(from) ?? []).filter((id) => id !== to);
    for (const id of queue) {
      if (id === to) return true;
      if (seen.has(id)) continue;
      seen.add(id);
      queue.push(...(next.get(id) ?? []));
    }
    return false;
  };
  return links.filter(({ source, target }) => !goesAround(source, target));
}

interface Slot {
  /** Vazio numa faixa. */
  id?: string;
  /** Quanto ocupa antes e depois do ponto em que as linhas entram. */
  before: number;
  after: number;
  cross: number;
  prev: Slot[];
  next: Slot[];
}

const mean = (slots: readonly Slot[], value: (slot: Slot) => number) => slots.reduce((sum, slot) => sum + value(slot), 0) / slots.length;

/** Quantas linhas se cruzam entre as camadas, na ordem em que estão. */
function crossings(layers: readonly Slot[][]): number {
  let total = 0;
  for (let i = 0; i + 1 < layers.length; i++) {
    const at = new Map(layers[i + 1]!.map((slot, index) => [slot, index]));
    const ends = layers[i]!.map((slot) => slot.next.map((n) => at.get(n)!));
    for (let a = 0; a < ends.length; a++) for (let b = a + 1; b < ends.length; b++) {
      for (const x of ends[a]!) for (const y of ends[b]!) if (x > y) total++;
    }
  }
  return total;
}

/** A melhor ordem de cada camada: cada um perto da média dos vizinhos, indo e voltando enquanto diminuir os cruzamentos. */
function order(layers: Slot[][]) {
  let best = layers.map((layer) => [...layer]);
  let least = crossings(best);
  for (let sweep = 0; sweep < SWEEPS && least > 0; sweep++) {
    const down = sweep % 2 === 0;
    for (let step = 1; step < layers.length; step++) {
      const i = down ? step : layers.length - 1 - step;
      const side = down ? "prev" : "next";
      const at = new Map(layers[down ? i - 1 : i + 1]!.map((slot, index) => [slot, index]));
      const key = new Map(layers[i]!.map((slot, index) => [slot, slot[side].length ? mean(slot[side], (n) => at.get(n)!) : index]));
      layers[i]!.sort((a, b) => key.get(a)! - key.get(b)!);
    }
    const now = crossings(layers);
    if (now < least) {
      least = now;
      best = layers.map((layer) => [...layer]);
    }
  }
  best.forEach((layer, i) => { layers[i] = layer; });
}

/**
 * Põe a camada o mais perto possível de onde cada um quer ficar, sem trocar a ordem nem encostar. Descontadas as distâncias mínimas,
 * é achar a sequência que não diminui mais próxima da desejada: quem disputa o mesmo lugar divide a diferença.
 */
function settle(layer: Slot[], wanted: readonly number[], cardGap: number) {
  let offset = 0;
  const offsets = layer.map((slot, i) => {
    const above = layer[i - 1];
    if (above) offset += above.after + slot.before + (above.id && slot.id ? cardGap : LANE_GAP);
    return offset;
  });
  const blocks: { sum: number; size: number }[] = [];
  layer.forEach((_, i) => {
    let block = { sum: wanted[i]! - offsets[i]!, size: 1 };
    while (blocks.length && blocks.at(-1)!.sum / blocks.at(-1)!.size > block.sum / block.size) {
      const last = blocks.pop()!;
      block = { sum: block.sum + last.sum, size: block.size + last.size };
    }
    blocks.push(block);
  });
  let i = 0;
  for (const block of blocks) for (let n = 0; n < block.size; n++, i++) layer[i]!.cross = block.sum / block.size + offsets[i]!;
}

/** `boxes` na ordem em que devem aparecer na camada; `links` só de uma camada para outra adiante. */
export function layoutGraph(boxes: readonly PlanBox[], links: readonly PlanLink[], vertical: boolean): PlanLayout {
  const direction = vertical ? "vertical" : "horizontal";
  const size = (box: PlanBox) => (box.lead ? LEAD_CARD : CARD);
  const layerOf = new Map(boxes.map((box) => [box.id, box.layer]));
  const layers: Slot[][] = Array.from({ length: Math.max(0, ...layerOf.values()) + 1 }, () => []);
  const slots = new Map<string, Slot>();
  const add = (layer: number, id?: string, before = 0, after = 0) => {
    const slot: Slot = { id, before, after, cross: 0, prev: [], next: [] };
    layers[layer]!.push(slot);
    return slot;
  };
  for (const box of boxes) {
    const { width, height } = size(box);
    slots.set(box.id, vertical ? add(box.layer, box.id, width / 2, width / 2) : add(box.layer, box.id, PORT_TOP, height - PORT_TOP));
  }
  const chains = links.map(({ source, target }) => {
    const chain = [slots.get(source)!];
    for (let layer = layerOf.get(source)! + 1; layer < layerOf.get(target)!; layer++) chain.push(add(layer));
    chain.push(slots.get(target)!);
    for (let i = 0; i + 1 < chain.length; i++) {
      chain[i]!.next.push(chain[i + 1]!);
      chain[i + 1]!.prev.push(chain[i]!);
    }
    return chain;
  });

  order(layers);
  const cardGap = CARD_GAP[direction];
  for (const layer of layers) settle(layer, layer.map(() => 0), cardGap);
  // Vai e volta para equilibrar. Acaba indo, para cada cartão ficar alinhado com aquele de que depende.
  for (let sweep = 0; sweep <= SWEEPS; sweep++) {
    const down = sweep % 2 === 0;
    for (const layer of down ? layers : [...layers].reverse()) {
      const side = down ? "prev" : "next";
      settle(layer, layer.map((slot) => (slot[side].length ? mean(slot[side], (n) => n.cross) : slot.cross)), cardGap);
    }
  }

  // Onde cada camada começa e acaba, com o maior cartão dela.
  let edge = 0;
  const bands = layers.map((_, layer) => {
    const from = edge;
    const thickness = Math.max(0, ...boxes.filter((box) => box.layer === layer).map((box) => (vertical ? size(box).height : size(box).width)));
    edge = from + thickness + LAYER_GAP[direction];
    return { from, to: from + thickness };
  });
  const positions = new Map(boxes.map((box) => {
    const { cross, before } = slots.get(box.id)!;
    const main = bands[box.layer]!.from;
    return [box.id, vertical ? { x: cross - before, y: main } : { x: main, y: cross - before }];
  }));
  const routes = chains.map((chain, i) => {
    const first = layerOf.get(links[i]!.source)!;
    return chain.map((slot, step) => ({ ...bands[first + step]!, cross: slot.cross }));
  });
  return { positions, routes };
}

/**
 * O caminho de uma linha: reto dentro das camadas e curvo só entre elas, onde não há cartões. `start` é onde o cartão de origem acaba
 * de verdade: na vertical, ele pode ser mais baixo que a camada.
 */
export function routePath(route: readonly Lane[], vertical: boolean, start: number): string {
  const point = (main: number, cross: number) => (vertical ? `${cross},${main}` : `${main},${cross}`);
  let path = `M ${point(start, route[0]!.cross)} L ${point(route[0]!.to, route[0]!.cross)}`;
  for (let i = 1; i < route.length; i++) {
    const before = route[i - 1]!;
    const lane = route[i]!;
    const half = (before.to + lane.from) / 2;
    path += ` C ${point(half, before.cross)} ${point(half, lane.cross)} ${point(lane.from, lane.cross)}`;
    if (i < route.length - 1) path += ` L ${point(lane.to, lane.cross)}`;
  }
  return path;
}
