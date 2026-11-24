import { useCallback, useState } from "react";

/**
 * Largura de um elemento, acompanhando mudanças (ref de callback). Antes da primeira medida,
 * ou sem layout (jsdom, que mede 0), vale `fallback`.
 */
export function useElementWidth<T extends HTMLElement>(fallback: number) {
  const [width, setWidth] = useState(fallback);
  const ref = useCallback((element: T | null) => {
    if (!element) return;
    const measure = () => {
      const next = element.getBoundingClientRect().width;
      if (next > 0) setWidth(next);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}
