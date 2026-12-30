/** O que a janela tem de usado aqui: o teste troca por uma de mentira. */
type Screen = Pick<Window, "addEventListener" | "devicePixelRatio">;

/**
 * Redimensionar sem redesenhar tudo do zero. A cada `resize` da janela o Excalidraw joga fora o desenho guardado de todos os
 * elementos, o que só faz falta quando a escala da tela muda (outro monitor, zoom do app). Num quadro de milhares de elementos isso
 * custa mais de um segundo por passo do arraste. O tamanho novo ele já recebe por um `ResizeObserver`, com o desenho guardado.
 *
 * Chame antes de montar o editor: só quem escuta primeiro segura o evento.
 */
export function keepDrawingOnResize(screen: Screen): void {
  let scale = screen.devicePixelRatio;
  screen.addEventListener("resize", (event) => {
    if (screen.devicePixelRatio === scale) event.stopImmediatePropagation();
    scale = screen.devicePixelRatio;
  }, true);
}
