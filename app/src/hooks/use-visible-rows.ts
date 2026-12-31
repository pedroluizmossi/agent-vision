import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { scaleOf } from "@/lib/scale";

/** Linhas a mais de cada lado: a rolagem não chega a mostrar o vazio, e o estado só muda de bloco em bloco. */
const BLOCK = 12;

/** A linha que ocupa a altura `y`. `tops`: onde cada linha começa e, no fim, a altura da lista. */
function rowAt(tops: readonly number[], y: number): number {
  let low = 0;
  let high = tops.length - 1;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (tops[middle]! <= y) low = middle;
    else high = middle - 1;
  }
  return low;
}

/** As linhas que cabem na parte visível, com folga e em blocos. `offset`: quanto da lista já passou do topo. */
export function visibleRange(tops: readonly number[], offset: number, viewport: number): [number, number] {
  const count = tops.length - 1;
  const clamp = (row: number) => Math.min(count, Math.max(0, row));
  const first = Math.floor(rowAt(tops, offset) / BLOCK) - 1;
  const last = offset + viewport <= 0 ? 0 : Math.ceil((rowAt(tops, offset + viewport) + 1) / BLOCK) + 1;
  return [clamp(first * BLOCK), clamp(last * BLOCK)];
}

function scrollerOf(el: Element): HTMLElement | null {
  for (let parent = el.parentElement; parent; parent = parent.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(parent).overflowY)) return parent;
  }
  return null;
}

/**
 * Quais linhas de uma lista montar, pela área que rola em volta dela. As alturas vêm prontas em `tops` (ver `rowAt`), então
 * nada é medido linha a linha. Sem layout (jsdom, que mede 0), monta todas. `reveal` rola até uma linha que pode não estar
 * montada ainda.
 */
export function useVisibleRows(tops: readonly number[]) {
  const count = tops.length - 1;
  const total = tops[count]!;
  const latest = useRef(tops);
  latest.current = tops;
  const list = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState<[number, number]>([0, BLOCK * 2]);

  const measure = useCallback(() => {
    const el = list.current;
    if (!el) return;
    const scroller = scrollerOf(el);
    const [start, end] = scroller && scroller.clientHeight > 0
      ? visibleRange(latest.current, (scroller.getBoundingClientRect().top - el.getBoundingClientRect().top) / scaleOf(scroller), scroller.clientHeight)
      : [0, latest.current.length - 1];
    setRange((old) => (old[0] === start && old[1] === end ? old : [start, end]));
  }, []);

  useLayoutEffect(() => {
    measure();
    const scroller = list.current && scrollerOf(list.current);
    if (!scroller) return;
    scroller.addEventListener("scroll", measure, { passive: true });
    const resized = new ResizeObserver(measure);
    resized.observe(scroller);
    return () => {
      scroller.removeEventListener("scroll", measure);
      resized.disconnect();
    };
  }, [measure, count, total]);

  const reveal = useCallback((index: number, toTop = false) => {
    const el = list.current;
    const scroller = el && scrollerOf(el);
    if (!scroller) return;
    const base = (el.getBoundingClientRect().top - scroller.getBoundingClientRect().top) / scaleOf(scroller);
    const top = base + latest.current[index]!;
    const bottom = base + latest.current[index + 1]!;
    if (toTop || top < 0) scroller.scrollTop += top;
    else if (bottom > scroller.clientHeight) scroller.scrollTop += bottom - scroller.clientHeight;
    measure();
  }, [measure]);

  return { list, start: Math.min(range[0], count), end: Math.min(range[1], count), reveal };
}
