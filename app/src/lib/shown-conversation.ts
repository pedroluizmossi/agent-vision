import { useEffect } from "react";

// As conversas à vista fora da rota, como a do painel do assistente: quem as olha não precisa de aviso.
const shown = new Map<string, number>();

/** Marca a conversa como à vista enquanto o componente está na tela. */
export function useShownConversation(id: string | null | undefined) {
  useEffect(() => {
    if (!id) return;
    shown.set(id, (shown.get(id) ?? 0) + 1);
    return () => {
      const left = (shown.get(id) ?? 1) - 1;
      if (left > 0) shown.set(id, left);
      else shown.delete(id);
    };
  }, [id]);
}

/** A tarefa está na tela: é a da rota ou a de um painel aberto. */
export const isConversationShown = (id: string) => location.hash.includes(id) || shown.has(id);
