import { useLayoutEffect, useState } from "react";
import { readingMessage, rememberReading, restoreReading } from "@/lib/scroll-memory";

/**
 * O ponto de leitura de uma conversa: guarda enquanto rola e volta a ele quando a área de rolagem nasce (ao abrir,
 * ao trocar de tela ou quando os arquivos dividem a coluna e remontam a conversa). `ready`: os eventos já carregaram.
 */
export function useReadingPoint(taskId: string, ready: boolean) {
  const [viewport, setViewport] = useState<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    if (!ready || !viewport || !readingMessage(taskId)) return;
    restoreReading(taskId, viewport);
    // O `stickToEnd` leva ao fim na primeira medição. Este observador nasceu depois do dele, então roda em seguida,
    // no mesmo quadro: a volta ao ponto de leitura solta o fim antes de a tela aparecer.
    const measured = new ResizeObserver(() => {
      measured.disconnect();
      restoreReading(taskId, viewport);
    });
    measured.observe(viewport);
    return () => measured.disconnect();
  }, [ready, viewport, taskId]);
  return {
    ref: setViewport,
    viewport,
    onScroll: (el: HTMLElement) => rememberReading(taskId, el),
    openAt: readingMessage(taskId),
  };
}
