import { FLIP_MEASURE, reducedMotion } from "./use-flip";

/**
 * O arraste de uma aba, como no navegador: ela segue o ponteiro no sentido da barra (`axis`) e as vizinhas abrem espaço. Enquanto dura,
 * só os estilos mudam; a ordem é gravada uma vez, ao soltar.
 */
export interface Slot {
  left: number;
  width: number;
}

/**
 * A posição em que a aba `from` cai com o deslocamento `offset`: ela troca com a vizinha quando a borda passa do meio dela.
 * Vale também para abas de larguras bem diferentes, em que comparar os centros exigiria arrastar demais.
 */
export function slotAt(slots: readonly Slot[], from: number, offset: number): number {
  const start = slots[from]!.left + offset;
  const end = start + slots[from]!.width;
  const middle = (slot: Slot) => slot.left + slot.width / 2;
  let to = from;
  while (to + 1 < slots.length && end > middle(slots[to + 1]!)) to += 1;
  while (to > 0 && to <= from && start < middle(slots[to - 1]!)) to -= 1;
  return to;
}

/** A que distância da borda a barra começa a rolar, e o passo máximo por quadro. */
const EDGE = 40;
const MAX_STEP = 14;

/** Quanto puxar uma aba na borda de um grupo, sem mudar de lugar, para ela entrar nele ou sair. */
export const EDGE_PULL = 16;
/** O quanto a aba passa do fim da barra, para dar para tirá-la do último grupo. */
const PAST_END = 40;

/** O que há na barra, na ordem: uma aba ou o nome de um grupo. */
export type Stop =
  | { tab: string; group?: string }
  | { chip: string; collapsed: boolean; color: string };

/** Onde a aba foi solta: logo depois de `after` (`null`: no começo), no grupo `group`. */
export interface TabDrop {
  after: Stop | null;
  group: string | undefined;
}

/**
 * O grupo em que cai a aba de `from` parada em `to`, com a borda esquerda a `past` px do lugar de descanso dela ali (negativo: por
 * cima de quem está antes). No meio de um grupo não há dúvida; depois da última aba dele, puxar para dentro entra e para fora sai.
 */
export function groupOf(stops: readonly Stop[], from: number, to: number, past: number): string | undefined {
  const dragged = stops[from]!;
  const own = "tab" in dragged ? dragged.group : undefined;
  const rest = stops.filter((_, i) => i !== from);
  const before = rest[to - 1];
  const after = rest[to];
  if (!before) return undefined;
  const group = "tab" in before ? before.group : before.chip;
  if (!group) return undefined;
  if (after && "tab" in after && after.group === group) return group;
  const pull = to !== from ? 0 : own === group ? EDGE_PULL : -EDGE_PULL;
  return past <= pull ? group : undefined;
}

export interface TabDrag {
  /** Onde está o ponteiro, no sentido da barra. */
  move: (at: number) => void;
  /** A aba vai para outro lugar da tela: na barra, tudo volta para onde estava enquanto isso. */
  rest: () => void;
  /** Termina. Com `commit`, grava o lugar novo, se mudou. */
  end: (commit: boolean) => void;
}

interface Slide {
  /** O que o arraste pega e as vizinhas, na ordem. Uma peça pode ser um elemento só ou um grupo inteiro. */
  pieces: readonly (readonly HTMLElement[])[];
  from: number;
  /** Onde o ponteiro pegou, no sentido da barra. */
  x: number;
  axis?: "x" | "y";
  /** O quanto a peça passa do fim da barra. */
  pastEnd?: number;
  /** A peça está em `to`, a `past` px do lugar de descanso dela ali. `resting`: voltou para onde estava. */
  onMove?: (to: number, past: number, resting: boolean) => void;
  /** Soltou em `to`: devolve o que grava o lugar novo, ou `null` se nada mudou. */
  onDrop: (to: number) => (() => void) | null;
  /** Antes de o React desenhar o resultado: desfaz o que `onMove` mudou nos elementos. */
  onEnd?: () => void;
}

function slide(bar: HTMLElement, { pieces, from, x, axis = "x", pastEnd = 0, onMove, onDrop, onEnd }: Slide): TabDrag {
  const down = axis === "y";
  const scroller = down ? "scrollTop" : "scrollLeft";
  // Numa coluna, `left` e `width` são o topo e a altura.
  const slotOf = (first: HTMLElement, last = first): Slot => {
    const start = first.getBoundingClientRect();
    const end = last.getBoundingClientRect();
    return down ? { left: start.top, width: end.bottom - start.top } : { left: start.left, width: end.right - start.left };
  };
  const dragged = pieces[from]!;
  const slots = pieces.map((els) => slotOf(els[0]!, els[els.length - 1]!));
  const own = slots[from]!;
  const last = slots[slots.length - 1]!;
  const min = slots[0]!.left - own.left;
  const max = last.left + last.width - (own.left + own.width) + pastEnd;
  const step = own.width + (parseFloat(getComputedStyle(bar)[down ? "rowGap" : "columnGap"]) || 0);
  const still = reducedMotion();
  const scrolled = bar[scroller];
  // Medido antes de a peça andar: o que ela passa do fim não conta como barra para rolar.
  const end = down ? bar.scrollHeight - bar.clientHeight : bar.scrollWidth - bar.clientWidth;
  let pointer = x;
  let to = from;
  let frame = 0;
  let resting = false;

  for (const el of dragged) el.dataset.dragging = "";
  if (!still) for (const el of pieces.flat()) if (!dragged.includes(el)) el.style.transition = "transform 140ms ease-out";

  const paint = () => {
    const offset = resting ? 0 : Math.max(min, Math.min(max, pointer - x + bar[scroller] - scrolled));
    to = slotAt(slots, from, offset);
    const place = to > from ? slots[to]!.left + slots[to]!.width - own.width : slots[to]!.left;
    onMove?.(to, own.left + offset - place, resting);
    pieces.forEach((els, index) => {
      const shift = index === from ? offset : index > from && index <= to ? -step : index < from && index >= to ? step : 0;
      for (const el of els) el.style.transform = shift ? `translate${down ? "Y" : "X"}(${shift}px)` : "";
    });
  };
  // Perto da borda a barra rola sozinha, mais depressa quanto mais perto (ou além) dela.
  const scroll = () => {
    const { left, width } = slotOf(bar);
    const right = left + width;
    const past = pointer < left + EDGE ? pointer - left - EDGE : pointer > right - EDGE ? pointer - right + EDGE : 0;
    const before = bar[scroller];
    if (past && !resting) {
      const by = Math.sign(past) * Math.min(MAX_STEP, Math.ceil((Math.abs(past) / EDGE) * MAX_STEP));
      bar[scroller] = Math.max(0, Math.min(end + pastEnd, before + by));
    }
    if (bar[scroller] !== before) paint();
    frame = requestAnimationFrame(scroll);
  };
  if (end > 0) frame = requestAnimationFrame(scroll);

  return {
    move(next) {
      pointer = next;
      resting = false;
      paint();
    },
    rest() {
      if (resting) return;
      resting = true;
      paint();
    },
    end(commit) {
      cancelAnimationFrame(frame);
      const save = commit ? onDrop(to) : null;
      const back = dragged[0]!.style.transform;
      for (const el of dragged) delete el.dataset.dragging;
      // Quem desliza até o lugar novo parte de onde aparece agora, e não de onde estava antes do arraste.
      if (save) bar.dispatchEvent(new Event(FLIP_MEASURE));
      onEnd?.();
      for (const el of pieces.flat()) {
        el.style.transition = "";
        el.style.transform = "";
      }
      if (save) save();
      else if (back && !still) for (const el of dragged) el.animate?.([{ transform: back }, { transform: "none" }], { duration: 160, easing: "ease-out" });
    },
  };
}

/** Os elementos da barra para cada item de `stops`, ou `null` se algum não está lá. */
function elementsOf(bar: HTMLElement, stops: readonly Stop[]): HTMLElement[] | null {
  const all = [...bar.querySelectorAll<HTMLElement>("[data-tab-key], [data-tab-group]")];
  const found = stops.map((stop) => all.find((el) => ("tab" in stop ? el.dataset.tabKey === stop.tab : el.dataset.tabGroup === stop.chip)));
  return found.every((el) => el !== undefined) ? found : null;
}

/** Começa a arrastar `key`. `stops` é por onde ela pode andar (as fixadas, ou as outras com os nomes dos grupos), na ordem. */
export function startTabDrag(bar: HTMLElement, key: string, stops: readonly Stop[], x: number, save: (drop: TabDrop) => void): TabDrag | null {
  const items = elementsOf(bar, stops);
  const from = stops.findIndex((stop) => "tab" in stop && stop.tab === key);
  if (from === -1 || !items) return null;
  const dragged = items[from]!;
  const origin = stops[from] as Extract<Stop, { tab: string }>;
  let group = origin.group;

  /** A linha do grupo já aparece na aba enquanto ela é arrastada: dá para ver se entrou ou saiu antes de soltar. */
  const line = (id: string | undefined) => {
    const chip = stops.find((stop) => "chip" in stop && stop.chip === id);
    if (chip && "chip" in chip) {
      dragged.dataset.grouped = "";
      dragged.style.setProperty("--series", chip.color);
    } else {
      delete dragged.dataset.grouped;
      dragged.style.removeProperty("--series");
    }
  };

  return slide(bar, {
    pieces: items.map((el) => [el]),
    from,
    x,
    pastEnd: stops.some((stop) => "chip" in stop) ? PAST_END : 0,
    onMove: (to, past, resting) => {
      const next = resting ? origin.group : groupOf(stops, from, to, past);
      if (next !== group) line(next);
      group = next;
    },
    onDrop: (to) => {
      if (to === from && group === origin.group) return null;
      const drop = { after: stops.filter((_, i) => i !== from)[to - 1] ?? null, group };
      return () => save(drop);
    },
    // Como o React deixou: é ele quem grava o grupo novo.
    onEnd: () => { if (group !== origin.group) line(origin.group); },
  });
}

/** Começa a arrastar `key` numa barra sem grupos. `keys` são as abas entre as quais ela pode andar. `save` recebe a aba cujo lugar ela toma. */
export function startOrderDrag(bar: HTMLElement, key: string, keys: readonly string[], x: number, axis: "x" | "y", save: (target: string) => void): TabDrag | null {
  const items = elementsOf(bar, keys.map((tab) => ({ tab })));
  const from = keys.indexOf(key);
  if (from === -1 || !items) return null;
  return slide(bar, { pieces: items.map((el) => [el]), from, x, axis, onDrop: (to) => (to === from ? null : () => save(keys[to]!)) });
}

/** As peças entre as quais um grupo anda: cada grupo com o nome e as abas dele, e cada aba solta. */
export function piecesOf(stops: readonly Stop[]): Stop[][] {
  const pieces: Stop[][] = [];
  for (const stop of stops) {
    const chip = pieces.at(-1)?.[0];
    if ("tab" in stop && stop.group && chip && "chip" in chip && chip.chip === stop.group) pieces.at(-1)!.push(stop);
    else pieces.push([stop]);
  }
  return pieces;
}

/** Começa a arrastar o grupo `id` inteiro, pelo nome. `save` recebe a posição nova entre as peças de `piecesOf`. */
export function startGroupDrag(bar: HTMLElement, id: string, stops: readonly Stop[], x: number, save: (to: number) => void): TabDrag | null {
  const pieces = piecesOf(stops).map((piece) => elementsOf(bar, piece));
  const from = piecesOf(stops).findIndex(([first]) => first && "chip" in first && first.chip === id);
  if (from === -1 || !pieces.every((piece) => piece !== null)) return null;
  return slide(bar, { pieces, from, x, onDrop: (to) => (to === from ? null : () => save(to)) });
}
