import type { SyntheticEvent } from "react";

/**
 * Para áreas de rolagem que são parada de tabulação (o viewport do ScrollArea do ui-sdk): o clique
 * marca o elemento com `data-av-pointer` e a regra em `index.css` esconde o anel de foco enquanto a
 * marca existir. A próxima tecla ou a saída do foco tira a marca, e o anel volta para quem usa o teclado.
 */
const clear = (event: SyntheticEvent<HTMLElement>) => event.currentTarget.removeAttribute("data-av-pointer");

export const pointerFocusProps = {
  onPointerDown: (event: SyntheticEvent<HTMLElement>) => event.currentTarget.setAttribute("data-av-pointer", ""),
  onKeyDown: clear,
  onBlur: clear,
};
