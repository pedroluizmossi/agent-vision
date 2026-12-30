import { useEffect, useRef } from "react";

/**
 * Mantém a lista no fim enquanto o usuário não rola para cima para ler. Rola a própria lista (e não
 * `scrollIntoView`, que também move a página e, nos navegadores novos, devolve uma Promise: devolvida
 * por um efeito, ela quebra a tela ao desmontar).
 */
export function useStickToEnd<T extends HTMLElement>(dep: unknown) {
  const ref = useRef<T>(null);
  const stuck = useRef(true);
  useEffect(() => {
    const el = ref.current;
    if (el && stuck.current) el.scrollTop = el.scrollHeight;
  }, [dep]);
  const onScroll = () => {
    const el = ref.current;
    if (el) stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };
  return { ref, onScroll };
}
