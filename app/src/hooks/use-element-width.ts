import { useCallback, useState } from "react";

/** Chama `onWidth` com a largura agora e a cada mudança; devolve quem para. Sem layout (jsdom, que mede 0), não chama. */
function watchWidth(element: Element, onWidth: (width: number) => void) {
  const measure = (entries?: ResizeObserverEntry[]) => {
    const observed = entries?.[0]?.borderBoxSize?.[0]?.inlineSize ?? entries?.[0]?.contentRect?.width;
    const width = observed && observed > 0 ? observed : element.getBoundingClientRect().width;
    if (width > 0) onWidth(width);
  };
  measure();
  const observer = new ResizeObserver((entries) => measure(entries));
  observer.observe(element);
  return () => observer.disconnect();
}

/**
 * Largura de um elemento, acompanhando mudanças (ref de callback). Antes da primeira medida,
 * ou sem layout, vale `fallback`. Redesenha a cada pixel: para só comparar com um limite, use
 * `useElementAtLeast`.
 */
export function useElementWidth<T extends HTMLElement>(fallback: number) {
  const [width, setWidth] = useState(fallback);
  const ref = useCallback((element: T | null) => (element ? watchWidth(element, setWidth) : undefined), []);
  return [ref, width] as const;
}

/**
 * Se o elemento tem ao menos `min` pixels de largura. O estado só muda ao cruzar o limite, então arrastar
 * um separador não redesenha o conteúdo a cada passo. Antes da primeira medida, ou sem layout, vale `fallback`.
 */
export function useElementAtLeast<T extends HTMLElement>(min: number, fallback: boolean) {
  const [atLeast, setAtLeast] = useState(fallback);
  const ref = useCallback(
    (element: T | null) => (element ? watchWidth(element, (width) => setAtLeast(width >= min)) : undefined),
    [min],
  );
  return [ref, atLeast] as const;
}
