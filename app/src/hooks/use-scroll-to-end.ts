import { useCallback, useEffect, useState } from "react";
import { createScrollAreaController } from "@ui-sdk/react/scroll-area";

/** Uma rolagem até este tempo depois de um gesto na conversa é da pessoa. */
const GESTURE_MS = 300;
/** Puxada pelo navegador, a rolagem para no fim, ou a poucas linhas dele se chegou texto no mesmo quadro. */
const PULLED_PX = 120;

/**
 * O controle da rolagem de uma conversa e a ida ao fim ao enviar uma mensagem. Quem envia quer ver o que mandou e a
 * resposta, mesmo tendo rolado para cima: ir ao fim também religa o `stickToEnd` do `ScrollArea`.
 *
 * Com `viewport`, só um gesto solta o fim. Quando o conteúdo encolhe (a área alargou, uma altura provisória virou a real), o
 * navegador puxa a rolagem para cima; se chega texto no mesmo quadro, o `stickToEnd` toma isso por alguém subindo para ler.
 */
export function useScrollToEnd(viewport?: HTMLElement | null) {
  const [controller] = useState(createScrollAreaController);
  // No quadro seguinte, o campo já encolheu e a mensagem já entrou. Antes disso, essa mudança de altura poderia
  // passar por uma rolagem para cima e soltar o fim de novo.
  const scrollToEnd = useCallback(() => void requestAnimationFrame(() => controller.scrollToEnd()), [controller]);
  useEffect(() => {
    if (!viewport) return;
    let following = false;
    let gesture = -Infinity;
    const onGesture = (event: Event) => { if (event.type !== "pointermove" || (event as PointerEvent).buttons) gesture = performance.now(); };
    const onScroll = () => {
      const left = viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop;
      const pulled = following && performance.now() - gesture > GESTURE_MS && left <= PULLED_PX;
      // No quadro seguinte, o `ScrollArea` já decidiu se soltou.
      requestAnimationFrame(() => {
        if (pulled && !controller.isSticking()) controller.scrollToEnd({ behavior: "instant" });
        following = controller.isSticking();
      });
    };
    // A barra de rolagem é irmã da área que rola.
    const area = viewport.parentElement ?? viewport;
    const gestures = ["wheel", "touchmove", "keydown", "pointerdown", "pointermove"] as const;
    for (const type of gestures) area.addEventListener(type, onGesture, { passive: true });
    viewport.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      for (const type of gestures) area.removeEventListener(type, onGesture);
      viewport.removeEventListener("scroll", onScroll);
    };
  }, [viewport, controller]);
  return { controller, scrollToEnd };
}
