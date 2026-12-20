import type { MouseEvent } from "react";

/**
 * Regras e estilos compartilhados pelos compositores de abas fecháveis do app
 * (`BottomPanel` e abas do editor em `TaskFiles`): mesma faixa em `--av-chrome`,
 * mesma aba ativa em `--av-surface` com linha inferior `--ui-primary`, clique do meio
 * para fechar e botão `×` discreto no hover/seleção.
 */

export const TAB_BAR_CLASS =
  "flex min-w-0 shrink-0 items-center gap-1 border-b border-[var(--av-border-subtle)] bg-[var(--av-chrome,var(--ui-background))] px-2 py-1";

export const TAB_WRAP_CLASS = "group/tab relative flex shrink-0 items-center";

export const TAB_BUTTON_CLASS =
  "text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] data-[selected]:bg-[var(--av-surface,var(--ui-background))] data-[selected]:text-fg data-[selected]:shadow-[inset_0_-2px_0_var(--ui-primary)] aria-selected:bg-[var(--av-surface,var(--ui-background))] aria-selected:text-fg aria-selected:shadow-[inset_0_-2px_0_var(--ui-primary)] flex max-w-56 shrink-0 items-center gap-1.5 rounded-sm py-1 ps-2 pe-6 text-xs";

export const TAB_CLOSE_CLASS =
  "text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] absolute end-1 grid size-4 place-items-center rounded-xs opacity-0 transition-opacity group-hover/tab:opacity-100 group-has-[[data-selected]]/tab:opacity-75 group-has-[[aria-selected='true']]/tab:opacity-75 hover:!opacity-100 focus-visible:opacity-100";

/** Fecha a aba com o botão do meio e bloqueia o auto-scroll no `mousedown`. */
export function middleClickClose(onClose: () => void) {
  return {
    onMouseDown: (e: MouseEvent) => {
      if (e.button === 1) e.preventDefault();
    },
    onAuxClick: (e: MouseEvent) => {
      if (e.button === 1) {
        e.preventDefault();
        onClose();
      }
    },
  };
}
