/** Onde abre o que sai do Markdown (tela cheia, confirmação de link): dentro do diálogo de quem o pediu, senão ele a deixa inerte. */
export const markdownPortal = () =>
  document.activeElement?.closest<HTMLElement>('[role="dialog"]:not([data-streamdown])') ?? document.body;
