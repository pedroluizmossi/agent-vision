/**
 * O terminal em que o foco está. Vários ficam montados ao mesmo tempo (as abas do painel e a tela), e quem trata uma
 * ação no catálogo é só o último a montar; por isso as ações `terminal.*` acham o alvo pelo elemento em foco.
 */
export interface TerminalOps {
  find: () => void;
  clear: () => void;
  /** Limpar apagaria por baixo de uma TUI, que ficaria quebrada: aí não há o que limpar. */
  canClear: () => boolean;
}

export const TERMINAL_SCOPE = "terminal";

const terminals = new WeakMap<Element, TerminalOps>();

/** `root` é o elemento com `data-scope="terminal"`. */
export function registerTerminal(root: Element, ops: TerminalOps) {
  terminals.set(root, ops);
  return () => {
    if (terminals.get(root) === ops) terminals.delete(root);
  };
}

export function terminalAt(target: EventTarget | null | undefined): TerminalOps | undefined {
  const root = target instanceof Element ? target.closest(`[data-scope="${TERMINAL_SCOPE}"]`) : null;
  return root ? terminals.get(root) : undefined;
}
