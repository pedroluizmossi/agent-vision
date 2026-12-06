import { useEffect, useState, type RefObject } from "react";

/**
 * Se o elemento está na tela (com uma folga de `margin`), acompanhando a rolagem: serve para um cartão só consultar
 * (e reler) o que mostra enquanto está à vista. Sem `IntersectionObserver` (jsdom), vale à vista.
 */
export function useInView(ref: RefObject<Element | null>, margin = "200px") {
  const [visible, setVisible] = useState(() => typeof IntersectionObserver === "undefined");
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      const last = entries.at(-1);
      if (last) setVisible(last.isIntersecting);
    }, { rootMargin: margin });
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, margin]);
  return visible;
}
