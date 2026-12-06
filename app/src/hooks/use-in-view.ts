import { useEffect, useState, type RefObject } from "react";

/**
 * Se o elemento já apareceu na tela (com uma folga de `margin`). Uma vez visto, fica `true`: serve para só
 * buscar o que um cartão mostra quando ele chega perto da tela. Sem `IntersectionObserver` (jsdom), vale visto.
 */
export function useInView(ref: RefObject<Element | null>, margin = "200px") {
  const [seen, setSeen] = useState(() => typeof IntersectionObserver === "undefined");
  useEffect(() => {
    const el = ref.current;
    if (seen || !el) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) setSeen(true);
    }, { rootMargin: margin });
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, margin, seen]);
  return seen;
}
