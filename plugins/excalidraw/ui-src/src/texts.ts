/** Os textos da moldura do editor. O idioma vem do app (`hostContext.locale`), e fora do português vale o inglês. */
const pt = {
  connecting: "Conectando…",
  loading: "Carregando…",
  ready: "Pronto",
  pending: "Alterações pendentes…",
  saving: "Salvando…",
  saved: "Salvo",
  error: (message: string) => `Erro: ${message}`,
  saveError: (message: string) => `Erro ao salvar: ${message}`,
  tooLarge: "o desenho passou do tamanho que dá para salvar. Apague ou divida parte dele em outro quadro",
  toolError: "erro na ferramenta",
  gone: "Este quadro foi apagado.",
  onlyHttps: "só links https:// abrem daqui",
  boards: "Quadros",
  hideBoards: "Ocultar quadros",
  newBoard: "+ Novo",
  deleteBoard: "Apagar quadro",
  confirmDelete: "Apagar?",
  board: "Quadro",
  mainBoard: "Quadro principal",
  untitled: "Sem título",
  titlePlaceholder: "Título do quadro",
  fit: "Ajustar",
  refresh: "Atualizar",
  send: "Enviar ao chat",
  sendHint: "Envia uma referência deste quadro para o rascunho da conversa",
  reference: (title: string, id: string, count: number) =>
    `Quadro Excalidraw "${title}" (id: ${id}, ${count} elementos). Use excalidraw__get_board ou excalidraw__get_board_image para inspecioná-lo.`,
};

const en: typeof pt = {
  connecting: "Connecting…",
  loading: "Loading…",
  ready: "Ready",
  pending: "Unsaved changes…",
  saving: "Saving…",
  saved: "Saved",
  error: (message) => `Error: ${message}`,
  saveError: (message) => `Could not save: ${message}`,
  tooLarge: "the drawing is too large to save. Delete part of it or move it to another board",
  toolError: "tool error",
  gone: "This board was deleted.",
  onlyHttps: "only https:// links open from here",
  boards: "Boards",
  hideBoards: "Hide boards",
  newBoard: "+ New",
  deleteBoard: "Delete board",
  confirmDelete: "Delete?",
  board: "Board",
  mainBoard: "Main board",
  untitled: "Untitled",
  titlePlaceholder: "Board title",
  fit: "Fit",
  refresh: "Refresh",
  send: "Send to chat",
  sendHint: "Adds a reference to this board to the conversation draft",
  reference: (title, id, count) =>
    `Excalidraw board "${title}" (id: ${id}, ${count} elements). Use excalidraw__get_board or excalidraw__get_board_image to inspect it.`,
};

export type Texts = typeof pt;

export const textsFor = (locale: string): Texts => (/^pt\b/i.test(locale) ? pt : en);

/** O idioma do Excalidraw mais próximo do que o app usa: o mesmo código, senão a mesma língua, senão o inglês. */
export function closestLanguage(locale: string, codes: string[]): string {
  const wanted = locale.toLowerCase();
  const [language] = wanted.split("-");
  return codes.find((code) => code.toLowerCase() === wanted)
    ?? codes.find((code) => code.toLowerCase().split("-")[0] === language)
    ?? "en";
}
