// Teclas que o xterm não trata como um terminal de desktop (`TerminalView.tsx`): copiar, colar e quebrar linha.
// Só entra aqui o que muda o que vai para o PTY; o resto é ação do catálogo (`terminal.*` em `app-actions.ts`).
// O xterm não trata Ctrl+Shift+C/V nem Ctrl/Shift+Insert por padrão; sem este filtro,
// Ctrl+Shift+C manda ^C ao PTY ou aciona o inspetor do navegador/CEF.

export interface TerminalKeyTarget {
  hasSelection(): boolean;
  getSelection(): string;
  clearSelection(): void;
}

export interface TerminalClipboardActions {
  /** `false` quando a área de transferência recusou o texto. */
  copy: (text: string) => Promise<boolean>;
  /** Omitido em logs só leitura (serviços). */
  paste?: () => void;
  /** Quebra a linha sem enviar. Só nas TUIs dos agents: num shell, Shift+Enter continua sendo Enter. */
  newline?: () => void;
}

/**
 * Filtro passado a `term.attachCustomKeyEventHandler`: devolve `false` quando o atalho foi tratado
 * aqui (impedindo o xterm de enviar a tecla ao PTY) e `true` para seguir o caminho normal.
 */
export function handleTerminalKey(
  event: KeyboardEvent,
  term: TerminalKeyTarget,
  actions: TerminalClipboardActions,
): boolean {
  if (event.altKey || event.metaKey) return true;
  const key = event.key.toLowerCase();

  // Copiar: Ctrl+Shift+C ou Ctrl+Insert (sempre bloqueia o envio ao PTY, mesmo sem seleção).
  const isExplicitCopy = (event.ctrlKey && event.shiftKey && key === "c")
    || (event.ctrlKey && !event.shiftKey && event.key === "Insert");
  if (isExplicitCopy) {
    event.preventDefault();
    if (event.type === "keydown" && term.hasSelection()) {
      void actions.copy(term.getSelection());
    }
    return false;
  }

  // Ctrl+C com texto selecionado copia e limpa a seleção (um segundo Ctrl+C envia SIGINT normalmente).
  if (event.ctrlKey && !event.shiftKey && key === "c" && term.hasSelection()) {
    event.preventDefault();
    if (event.type === "keydown") {
      // Se a cópia falhar, a seleção fica: sumir com ela pareceria que copiou.
      void actions.copy(term.getSelection()).then((copied) => { if (copied) term.clearSelection(); });
    }
    return false;
  }

  // Colar: Ctrl+Shift+V ou Shift+Insert (Ctrl+V simples segue pelo evento nativo `paste` do xterm).
  const isExplicitPaste = (event.ctrlKey && event.shiftKey && key === "v")
    || (!event.ctrlKey && event.shiftKey && event.key === "Insert");
  if (isExplicitPaste && actions.paste) {
    event.preventDefault();
    if (event.type === "keydown") {
      actions.paste();
    }
    return false;
  }

  // O xterm manda o mesmo `\r` com ou sem Shift, e a TUI enviaria o pedido pela metade.
  if (actions.newline && event.key === "Enter" && event.shiftKey && !event.ctrlKey && !event.isComposing) {
    event.preventDefault();
    if (event.type === "keydown") actions.newline();
    return false;
  }

  return true;
}
