import { useEffect, useRef, type RefObject } from "react";

/** Quanto tempo a linha achada (busca, "Atenção") fica destacada. */
const HIGHLIGHT_MS = 1600;

/** Rola até a linha `field` do registro da aba Sistema, dá o foco e a destaca por um instante; `done` avisa o fim. */
export function useFieldHighlight(root: RefObject<HTMLElement | null>, field: string | undefined, done: () => void) {
  const finish = useRef(done);
  finish.current = done;
  useEffect(() => {
    if (!field) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let row: HTMLElement | null | undefined;
    // A linha pode depender do dado que ainda chega: tenta de novo por alguns instantes.
    const find = (attempt: number) => {
      row = root.current?.querySelector<HTMLElement>(`[data-system-field="${field}"]`);
      if (!row) {
        if (attempt < 30) timer = setTimeout(() => find(attempt + 1), 100);
        else finish.current();
        return;
      }
      row.scrollIntoView?.({ block: "center" });
      row.setAttribute("data-highlight", "");
      row.setAttribute("tabindex", "-1");
      row.focus({ preventScroll: true });
      timer = setTimeout(() => finish.current(), HIGHLIGHT_MS);
    };
    const frame = requestAnimationFrame(() => find(0));
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
      row?.removeAttribute("data-highlight");
    };
  }, [field, root]);
}
