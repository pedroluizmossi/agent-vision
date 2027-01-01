import { useLayoutEffect, useRef, useSyncExternalStore } from "react";
import { scaleOf } from "@/lib/scale";

/**
 * Leva a rolagem até uma mensagem que a conversa ainda não montou (`useTranscriptWindow`). O painel de detalhes e a
 * conversa são irmãos na tela: quem mostra a conversa registra como montar uma mensagem, e o painel só pede.
 */
type Reveal = (messageId: string) => void;

const windows = new Set<Reveal>();

export function onReveal(reveal: Reveal): () => void {
  windows.add(reveal);
  return () => { windows.delete(reveal); };
}

const escapeId = (id: string) => (typeof CSS !== "undefined" && typeof CSS.escape === "function" ? CSS.escape(id) : id.replace(/["\\]/g, "\\$&"));

/** Rola até o bloco do subagente, montando antes a mensagem dele; sem o bloco (outro cartão no lugar), até a mensagem. */
export function jumpToSubagent(id: string, messageId: string) {
  const block = () => document.querySelector(`[data-subagent="${escapeId(id)}"]`);
  if (!block()) for (const reveal of windows) reveal(messageId);
  (block() ?? document.querySelector(`[data-message="${escapeId(messageId)}"]`))?.scrollIntoView({ behavior: "smooth", block: "center" });
}

/** A chamada que a tela pediu para ver: os blocos fechados em volta dela abrem (`useRevealed`). */
let revealed: { id: string } | null = null;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};

/** Avisa quem tem dentro uma chamada pedida por [`jumpToCall`], a cada pedido. */
export function useRevealed(ids: readonly string[], open: () => void) {
  const asked = useSyncExternalStore(subscribe, () => revealed);
  const mine = asked != null && ids.includes(asked.id) ? asked : null;
  const done = useRef<object | null>(null);
  useLayoutEffect(() => {
    if (!mine || done.current === mine) return;
    done.current = mine;
    open();
  });
}

/** Quantos quadros esperar a chamada aparecer: cada bloco fechado só monta o de dentro depois de abrir. */
const REVEAL_FRAMES = 12;

/** A conversa em volta de `from`: a menor parte da tela com ele e com alguma mensagem. Sem ela, a tela toda. */
function conversationOf(from: Element | null | undefined): ParentNode {
  for (let el = from ?? null; el; el = el.parentElement) if (el.querySelector("[data-message]")) return el;
  return document;
}

/**
 * Mostra uma chamada na conversa, aberta e no meio da tela. `from` é de onde veio o pedido: a mesma conversa pode estar duas vezes na
 * tela (no cartão do Canvas e ao lado), e rola a de quem clicou. A de um subagente com a própria tela não está ali: leva ao bloco dele,
 * e na falta dele, à mensagem.
 */
export function jumpToCall({ id, message, parent }: { id: string; message: string; parent?: string }, from?: Element | null) {
  const root = conversationOf(from);
  const find = (selector: string, value: string) => root.querySelector<HTMLElement>(`[${selector}="${escapeId(value)}"]`);
  if (!find("data-message", message)) for (const reveal of windows) reveal(message);
  revealed = { id };
  for (const listener of listeners) listener();
  const look = (left: number, steady: number) => {
    const call = find("data-call", id);
    const target = call ?? (left > 0 ? null : (parent && find("data-subagent", parent)) || find("data-message", message));
    target?.scrollIntoView({ block: "center" });
    // As mensagens fora da tela têm altura provisória: a posição é conferida de novo nos quadros seguintes.
    if (left > 0 && steady > 0) requestAnimationFrame(() => look(left - 1, call ? steady - 1 : steady));
    // O pedido foi atendido: um bloco montado depois não abre por causa dele.
    else revealed = null;
  };
  look(REVEAL_FRAMES, 3);
}

/** A linha de uma mensagem dentro de `root`, montando-a antes se a conversa ainda não chegou nela. */
export function mountedMessage(root: HTMLElement, messageId: string): HTMLElement | null {
  const row = () => root.querySelector<HTMLElement>(`[data-message="${escapeId(messageId)}"]`);
  if (!row()) for (const reveal of windows) reveal(messageId);
  return row();
}

/**
 * Leva a mensagem ao topo de `root`. Sem animação: as mensagens fora da tela têm altura provisória
 * (`content-visibility`), e o destino muda conforme elas aparecem. Por isso a posição é conferida de novo nos quadros seguintes.
 */
export function scrollToMessage(root: HTMLElement, messageId: string, target: (row: HTMLElement) => DOMRect | undefined = () => undefined) {
  const row = mountedMessage(root, messageId);
  if (!row) return;
  row.style.contentVisibility = "visible";
  const settle = (left: number) => {
    if (!row.isConnected) return;
    const inside = target(row);
    const top = ((inside ?? row.getBoundingClientRect()).top - root.getBoundingClientRect().top) / scaleOf(root);
    root.scrollTop += top - (inside ? root.clientHeight / 3 : 16);
    if (left > 0) requestAnimationFrame(() => settle(left - 1));
  };
  settle(3);
}
