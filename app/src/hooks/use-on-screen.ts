import { useCallback, useState } from "react";

/**
 * Se o elemento está à vista. Um ancestral com `display: none` (a janela de ferramentas em tela cheia esconde a
 * tela sem desmontá-la) conta como fora de vista, e antes da primeira medida também.
 */
export function useOnScreen<T extends Element>() {
  const [seen, setSeen] = useState(false);
  const ref = useCallback((element: T | null) => {
    if (!element) return;
    const observer = new IntersectionObserver((entries) => setSeen(entries.at(-1)?.isIntersecting ?? false));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, seen] as const;
}
