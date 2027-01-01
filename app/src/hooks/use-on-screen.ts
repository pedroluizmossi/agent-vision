import { useCallback, useState } from "react";

/**
 * Se o elemento está à vista. Um ancestral com `display: none` (a janela de ferramentas em tela cheia esconde a
 * tela sem desmontá-la) conta como fora de vista, e antes da primeira medida também. `near`: quantos pixels antes de
 * aparecer já conta.
 */
export function useOnScreen<T extends Element>(near = 0) {
  const [seen, setSeen] = useState(false);
  const ref = useCallback((element: T | null) => {
    if (!element) return;
    const observer = new IntersectionObserver((entries) => setSeen(entries.at(-1)?.isIntersecting ?? false),
      // `scrollMargin`: a tela rola dentro de um bloco, que corta o `rootMargin`.
      near ? { rootMargin: `${near}px`, scrollMargin: `${near}px` } as IntersectionObserverInit : undefined);
    observer.observe(element);
    return () => observer.disconnect();
  }, [near]);
  return [ref, seen] as const;
}
