import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { scaleOf } from "@/lib/scale";
import { onReveal } from "@/lib/transcript-reveal";

/** Mensagens montadas ao abrir a conversa. Se não enchem a tela, o observador traz as de cima. */
export const TRANSCRIPT_TAIL = 6;
/** Mensagens que entram de cada vez ao rolar para cima. */
export const TRANSCRIPT_PAGE = 10;
/** Distância do topo, em px, em que a próxima leva já entra: a pessoa não chega a ver o corte. */
const AHEAD = 1200;

type Identified = { id: string };

/** Onde a janela começa ao abrir: no fim da conversa, ou antes, para alcançar a mensagem em que a leitura parou. */
export function openingStart(messages: ReadonlyArray<Identified>, openAt?: string): number {
  const tail = Math.max(0, messages.length - TRANSCRIPT_TAIL);
  const reading = openAt === undefined ? -1 : messages.findIndex((m) => m.id === openAt);
  return reading < 0 ? tail : Math.min(tail, reading);
}

function scrollerOf(el: Element): HTMLElement | null {
  for (let parent = el.parentElement; parent; parent = parent.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(parent).overflowY)) return parent;
  }
  return null;
}

/**
 * Monta só o fim da conversa e traz as mensagens antigas conforme a pessoa rola para cima: abrir ou voltar a uma
 * conversa longa custa o que cabe na tela, não o histórico inteiro. A janela é presa ao id da primeira mensagem
 * montada, então as que chegam no fim não tiram nenhuma de cima, e o que já foi montado continua montado.
 */
export function useTranscriptWindow(messages: ReadonlyArray<Identified>, enabled: boolean, openAt?: string) {
  const [first, setFirst] = useState<string | null>(null);
  const list = useRef<HTMLOListElement>(null);
  const sentinel = useRef<HTMLLIElement>(null);
  const anchor = useRef<{ el: Element; top: number } | null>(null);

  let start = 0;
  if (enabled && messages.length > 0) {
    start = first === null ? -1 : messages.findIndex((m) => m.id === first);
    // Conversa que acabou de carregar, ou que voltou a um ponto anterior e perdeu a primeira mensagem montada.
    if (start < 0) {
      start = openingStart(messages, openAt);
      setFirst(messages[start]!.id);
    }
  }

  const reveal = useCallback((to: number) => {
    const el = list.current?.querySelector(":scope > li[data-message]");
    anchor.current = el ? { el, top: el.getBoundingClientRect().top } : null;
    setFirst(messages[Math.max(0, to)]?.id ?? null);
  }, [messages]);

  // O que entra em cima empurra a conversa: a rolagem compensa, e o texto que a pessoa lê fica parado. A âncora
  // do navegador não basta, porque ela não age com a rolagem no topo.
  useLayoutEffect(() => {
    const kept = anchor.current;
    anchor.current = null;
    const scroller = kept?.el.isConnected ? scrollerOf(kept.el) : null;
    if (kept && scroller) scroller.scrollTop += (kept.el.getBoundingClientRect().top - kept.top) / scaleOf(scroller);
  }, [start]);

  const latest = useRef(reveal);
  useLayoutEffect(() => { latest.current = reveal; }, [reveal]);
  useEffect(() => {
    const el = sentinel.current;
    if (start === 0 || !el) return;
    // Refeito a cada leva: o observador novo avisa de novo se o começo da janela continua à vista.
    const observer = new IntersectionObserver(
      (entries) => { if (entries.some((entry) => entry.isIntersecting)) latest.current(start - TRANSCRIPT_PAGE); },
      { root: scrollerOf(el), rootMargin: `${AHEAD}px 0px 0px 0px` },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [start]);

  // O pedido vem de um clique fora da conversa: a mensagem precisa estar montada quando ele voltar.
  useEffect(() => onReveal((id) => {
    const index = messages.findIndex((m) => m.id === id);
    if (index >= 0 && index < start) flushSync(() => reveal(index));
  }), [messages, start, reveal]);

  const revealAll = () => {
    // O botão some com a última leva: o foco vai para a área que rola, e não se perde.
    if (sentinel.current) scrollerOf(sentinel.current)?.focus({ preventScroll: true });
    reveal(0);
  };
  return { start, list, sentinel, revealAll };
}
