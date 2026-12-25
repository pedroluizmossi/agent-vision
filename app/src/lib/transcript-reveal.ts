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
