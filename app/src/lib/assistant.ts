// O assistente que controla o agent-vision (ADR 0039) no app: quem é a conversa dele, o nível e as mudanças que ele
// pediu. As regras são do daemon; aqui só se lê e se manda a resposta do usuário.
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api, type AssistantAction, type AssistantLevel, type AssistantSettings, type Task } from "@/api";
import { upsertTask } from "@/lib/daemon/task-sync";

/** A meta que só o token mestre grava e que faz de um chat a conversa do assistente. */
export const ASSISTANT_ROLE = "assistant.role";
export const ASSISTANT_CONVERSATION = "conversation";
export const ASSISTANT_LEVEL = "assistant.level";
/** Valor do seletor de pasta do novo chat que abre o assistente, sem projeto. */
export const ASSISTANT_FOLDER = "@assistant";

export const ASSISTANT_KEY = ["assistant"] as const;
export const assistantActionsKey = (taskId: string) => ["assistant-actions", taskId] as const;

/** A tarefa é a conversa do assistente (a marca do daemon, e não ser subtarefa). */
export const isAssistantConversation = (task: Pick<Task, "meta" | "parent_id">) =>
  !task.parent_id && task.meta?.[ASSISTANT_ROLE] === ASSISTANT_CONVERSATION;

/** O nível próprio da conversa, se o usuário escolheu um. */
export function conversationLevel(task: Pick<Task, "meta">): AssistantLevel | null {
  const level = task.meta?.[ASSISTANT_LEVEL];
  return level === "ask" || level === "full" ? level : null;
}

export function useAssistantSettings(enabled = true) {
  return useQuery({ queryKey: ASSISTANT_KEY, queryFn: () => api.assistant(), enabled, staleTime: 30_000 });
}

export function useSetAssistantLevel() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (level: AssistantLevel) => api.setAssistantLevel(level),
    onSuccess: (settings: AssistantSettings) => qc.setQueryData(ASSISTANT_KEY, settings),
  });
}

export function useAssistantActions(taskId: string, enabled: boolean) {
  return useQuery({ queryKey: assistantActionsKey(taskId), queryFn: () => api.assistantActions(taskId), enabled });
}

/** O aviso do barramento (`assistant_actions`) relê a lista da conversa. */
export const invalidateAssistantActions = (qc: QueryClient, taskId: string) =>
  qc.invalidateQueries({ queryKey: assistantActionsKey(taskId) });

/** A resposta do usuário a um pedido pendente. */
export function useDecideAssistantAction(taskId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: ["assistant-decide", taskId],
    mutationFn: ({ id, approve }: { id: string; approve: boolean }) => api.decideAssistantAction(taskId, id, approve),
    onSuccess: (action: AssistantAction) =>
      qc.setQueryData<AssistantAction[]>(assistantActionsKey(taskId), (list) => list?.map((a) => (a.id === action.id ? action : a))),
    // Pedido já respondido em outra janela, ou vencido: a lista diz como ficou.
    onSettled: () => invalidateAssistantActions(qc, taskId),
  });
}

/** Põe a conversa num nível só dela, ou a devolve ao padrão. */
export function useSetConversationLevel(taskId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (level: AssistantLevel | null) => api.setAssistantConversationLevel(taskId, level),
    onSuccess: (task: Task) => upsertTask(qc, task),
  });
}
