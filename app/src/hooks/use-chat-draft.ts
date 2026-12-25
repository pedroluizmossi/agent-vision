import { useCallback } from "react";
import { usePersistentState } from "./use-persistent-state";

/** O lugar onde o chat novo é escrito: cada um tem o próprio rascunho. */
export type ChatDraftContext = "home" | "chat" | `project:${string}` | `workspace:${string}`;

export const chatDraftKey = (context: ChatDraftContext) => `av.chatDraft.${context}`;

/**
 * A primeira mensagem ainda não enviada. Cada tecla é gravada na hora: com espera, sair da tela logo depois do envio
 * gravaria o texto antigo por cima da limpeza. O contexto é o da montagem: a tela remonta quando ele muda.
 */
export function useChatDraft(context: ChatDraftContext) {
  const key = chatDraftKey(context);
  const [prompt, setPrompt] = usePersistentState(key, "");
  /** O texto `sent` foi enviado. O que foi escrito depois dele fica, e a tela pode já ter saído (só o gravado muda). */
  const clear = useCallback((sent: string) => {
    try {
      if (localStorage.getItem(key) === JSON.stringify(sent)) localStorage.removeItem(key);
    } catch {
      // Armazenamento indisponível: limpa só o que está na tela.
    }
    setPrompt((current) => (current === sent ? "" : current));
  }, [key, setPrompt]);
  return { prompt, setPrompt, clear };
}
