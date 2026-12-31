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

export interface TabDrag {
  /** Onde está o ponteiro, no sentido da barra. */
  move: (at: number) => void;
  /** A aba vai para outro lugar da tela: na barra, tudo volta para onde estava enquanto isso. */
  rest: () => void;
  /** Termina e devolve a chave da aba cujo lugar a arrastada toma (`null`: ficou onde estava). `commit` grava a ordem. */
  end: (commit: ((target: string) => void) | null) => void;
}

/** Começa a arrastar `key`. `peers` são as abas entre as quais ela pode andar (as fixadas, ou as outras), na ordem. */
export function startTabDrag(bar: HTMLElement, key: string, peers: readonly string[], x: number, axis: "x" | "y" = "x"): TabDrag | null {
  const down = axis === "y";
  const scroller = down ? "scrollTop" : "scrollLeft";
  // Numa coluna, `left` e `width` são o topo e a altura.
  const slotOf = (el: HTMLElement): Slot => {
    const box = el.getBoundingClientRect();
    return down ? { left: box.top, width: box.height } : { left: box.left, width: box.width };
  };
  const all = [...bar.querySelectorAll<HTMLElement>("[data-tab-key]")];
  const found = peers.map((peer) => all.find((el) => el.dataset.tabKey === peer));
  const from = peers.indexOf(key);
  if (from === -1 || found.some((el) => !el)) return null;
  const items = found as HTMLElement[];
  const dragged = items[from]!;
  const slots = items.map(slotOf);
  const last = slots[slots.length - 1]!;
  const min = slots[0]!.left - slots[from]!.left;
  const max = last.left + last.width - (slots[from]!.left + slots[from]!.width);
  const gap = slots.length > 1 ? slots[1]!.left - (slots[0]!.left + slots[0]!.width) : 0;
  const step = slots[from]!.width + gap;
  const still = reducedMotion();
  const scrolled = bar[scroller];
  let pointer = x;
  let to = from;
  let frame = 0;
  let resting = false;

  dragged.dataset.dragging = "";
  for (const el of items) if (el !== dragged && !still) el.style.transition = "transform 140ms ease-out";

  const paint = () => {
    const offset = resting ? 0 : Math.max(min, Math.min(max, pointer - x + bar[scroller] - scrolled));
    to = slotAt(slots, from, offset);
    items.forEach((el, index) => {
      const shift = el === dragged ? offset : index > from && index <= to ? -step : index < from && index >= to ? step : 0;
      el.style.transform = shift ? `translate${down ? "Y" : "X"}(${shift}px)` : "";
    });
  };
  // Perto da borda a barra rola sozinha, mais depressa quanto mais perto (ou além) dela.
  const scroll = () => {
    const { left, width } = slotOf(bar);
    const right = left + width;
    const past = pointer < left + EDGE ? pointer - left - EDGE : pointer > right - EDGE ? pointer - right + EDGE : 0;
    const before = bar[scroller];
    if (past && !resting) bar[scroller] += Math.sign(past) * Math.min(MAX_STEP, Math.ceil((Math.abs(past) / EDGE) * MAX_STEP));
    if (bar[scroller] !== before) paint();
    frame = requestAnimationFrame(scroll);
  };
  if (down ? bar.scrollHeight > bar.clientHeight : bar.scrollWidth > bar.clientWidth) frame = requestAnimationFrame(scroll);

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
      const target = commit && to !== from ? peers[to]! : null;
      const back = dragged.style.transform;
      delete dragged.dataset.dragging;
      // Quem desliza até o lugar novo parte de onde aparece agora, e não de onde estava antes do arraste.
      if (target) bar.dispatchEvent(new Event(FLIP_MEASURE));
      for (const el of items) {
        el.style.transition = "";
        el.style.transform = "";
      }
      if (target) commit!(target);
      else if (back && !still) dragged.animate?.([{ transform: back }, { transform: "none" }], { duration: 160, easing: "ease-out" });
    },
  };
}
