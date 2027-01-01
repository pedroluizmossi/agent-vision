import { createContext, useContext } from "react";
import type { RemoteAction } from "@/api";

/**
 * Dentro da conversa de uma tarefa de outra máquina, as respostas (perguntas e permissões) vão por ela: o id da tarefa não existe em
 * `/api/tasks`. Os hooks de `mutations.ts` leem daqui, e os cartões são os mesmos das tarefas locais.
 */
export const RemoteConversation = createContext<((action: RemoteAction) => Promise<unknown>) | null>(null);

export const useRemoteConversation = () => useContext(RemoteConversation);
