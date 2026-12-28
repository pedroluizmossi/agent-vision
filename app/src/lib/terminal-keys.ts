// Atalhos padrão de copiar e colar no xterm (`TerminalView.tsx`).
// O xterm não trata Ctrl+Shift+C/V nem Ctrl/Shift+Insert por padrão; sem este filtro,
// Ctrl+Shift+C manda ^C ao PTY ou aciona o inspetor do navegador/CEF.

export interface TerminalKeyTarget {
  hasSelection(): boolean;
  getSelection(): string;
  clearSelection(): void;
}

export interface TerminalClipboardActions {
  copy: (text: string) => void;
  /** Omitido em logs só leitura (serviços). */
  paste?: () => void;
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
      actions.copy(term.getSelection());
    }
    return false;
  }

  // Ctrl+C com texto selecionado copia e limpa a seleção (um segundo Ctrl+C envia SIGINT normalmente).
  if (event.ctrlKey && !event.shiftKey && key === "c" && term.hasSelection()) {
    event.preventDefault();
    if (event.type === "keydown") {
      actions.copy(term.getSelection());
      term.clearSelection();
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

  return true;
}
