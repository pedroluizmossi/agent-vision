import { useCallback, useLayoutEffect, useRef, useState } from "react";

/** Linhas a mais de cada lado: a rolagem não chega a mostrar o vazio, e o estado só muda de bloco em bloco. */
const BLOCK = 12;

/** As linhas de altura fixa que cabem na parte visível, com folga e em blocos. `offset`: quanto da lista já passou do topo. */
export function visibleRange(offset: number, viewport: number, rowHeight: number, count: number): [number, number] {
  const first = Math.floor(offset / rowHeight / BLOCK) - 1;
  const last = Math.ceil((offset + viewport) / rowHeight / BLOCK) + 1;
  const clamp = (row: number) => Math.min(count, Math.max(0, row));
  return [clamp(first * BLOCK), clamp(last * BLOCK)];
}

function scrollerOf(el: Element): HTMLElement | null {
  for (let parent = el.parentElement; parent; parent = parent.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(parent).overflowY)) return parent;
  }
  return null;
}

/**
 * Quais linhas de uma lista de altura fixa montar, pela área que rola em volta dela. Sem layout (jsdom, que mede 0),
 * monta todas. `reveal` rola até uma linha que pode não estar montada ainda.
 */
export function useVisibleRows(count: number, rowHeight: number) {
  const list = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState<[number, number]>([0, BLOCK * 2]);

  const measure = useCallback(() => {
    const el = list.current;
    if (!el) return;
    const scroller = scrollerOf(el);
    const [start, end] = scroller && scroller.clientHeight > 0
      ? visibleRange(scroller.getBoundingClientRect().top - el.getBoundingClientRect().top, scroller.clientHeight, rowHeight, count)
      : [0, count];
    setRange((old) => (old[0] === start && old[1] === end ? old : [start, end]));
  }, [count, rowHeight]);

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
  }, [measure]);

  const reveal = useCallback((index: number) => {
    const el = list.current;
    const scroller = el && scrollerOf(el);
    if (!scroller) return;
    const top = el.getBoundingClientRect().top - scroller.getBoundingClientRect().top + index * rowHeight;
    if (top < 0) scroller.scrollTop += top;
    else if (top + rowHeight > scroller.clientHeight) scroller.scrollTop += top + rowHeight - scroller.clientHeight;
    measure();
  }, [rowHeight, measure]);

  return { list, start: Math.min(range[0], count), end: Math.min(range[1], count), reveal };
}
