import { useCallback, useState } from "react";
import { createScrollAreaController } from "@ui-sdk/react/scroll-area";

/**
 * O controle da rolagem de uma conversa e a ida ao fim ao enviar uma mensagem. Quem envia quer ver o que mandou e a
 * resposta, mesmo tendo rolado para cima: ir ao fim também religa o `stickToEnd` do `ScrollArea`.
 */
export function useScrollToEnd() {
  const [controller] = useState(createScrollAreaController);
  // No quadro seguinte, o campo já encolheu e a mensagem já entrou. Antes disso, essa mudança de altura poderia
  // passar por uma rolagem para cima e soltar o fim de novo.
  const scrollToEnd = useCallback(() => void requestAnimationFrame(() => controller.scrollToEnd()), [controller]);
  return { controller, scrollToEnd };
}
