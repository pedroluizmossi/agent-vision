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
    const top = (inside ?? row.getBoundingClientRect()).top - root.getBoundingClientRect().top;
    root.scrollTop += top - (inside ? root.clientHeight / 3 : 16);
    if (left > 0) requestAnimationFrame(() => settle(left - 1));
  };
  settle(3);
}
