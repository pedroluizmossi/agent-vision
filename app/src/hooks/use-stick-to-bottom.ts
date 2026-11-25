import { useEffect, useLayoutEffect, useRef } from "react";

/** Folga, em px, para ainda contar como "no fim" da rolagem. */
const SLACK = 24;

const atEnd = (el: HTMLElement) => el.scrollTop + el.clientHeight >= el.scrollHeight - SLACK;

/**
 * Mantém a rolagem de `el` grudada no fim quando `content` muda (uma conversa que ganha mensagens),
 * mas só se ela já estava no fim antes da mudança: quem subiu para ler não é puxado. O primeiro conteúdo
 * não rola (a tela abre no começo, como antes).
 */
export function useStickToBottom(el: HTMLElement | null, content: unknown) {
  const atBottom = useRef(false);
  const previous = useRef<unknown>(undefined);

  // A posição é lida quando a pessoa rola, antes de o conteúdo novo crescer a página.
  useEffect(() => {
    if (!el) return;
    const onScroll = () => { atBottom.current = atEnd(el); };
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [el]);

  useLayoutEffect(() => {
    if (!el) return;
    if (previous.current !== undefined && content !== undefined && previous.current !== content && atBottom.current) {
      el.scrollTop = el.scrollHeight;
    }
    // Sem conteúdo (outra sessão carregando, outra aba): o próximo conta como primeiro e não rola.
    previous.current = content;
    atBottom.current = atEnd(el);
  }, [el, content]);
}
