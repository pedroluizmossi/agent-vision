import { useCallback, useRef, useState } from "react";

/** Se há conteúdo escondido antes e depois do que um contêiner com rolagem horizontal mostra. */
export function useOverflow() {
  const [state, setState] = useState({ start: false, end: false });
  const cleanup = useRef<(() => void) | null>(null);
  const ref = useCallback((el: HTMLElement | null) => {
    cleanup.current?.();
    cleanup.current = null;
    if (!el) return;
    const measure = () => {
      // Larguras quebradas deixam até 1 px de sobra com tudo à vista.
      const start = el.scrollLeft > 1;
      const end = el.scrollWidth - el.clientWidth - el.scrollLeft > 1;
      setState((now) => (now.start === start && now.end === end ? now : { start, end }));
    };
    // O tamanho do contêiner não diz quando um item entra, sai ou muda de nome.
    const resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    const items = new MutationObserver(measure);
    resize?.observe(el);
    items.observe(el, { childList: true, subtree: true, characterData: true });
    el.addEventListener("scroll", measure, { passive: true });
    measure();
    cleanup.current = () => {
      resize?.disconnect();
      items.disconnect();
      el.removeEventListener("scroll", measure);
    };
  }, []);
  return { ref, ...state };
}
