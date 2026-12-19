// O assistente que controla o agent-vision (ADR 0039) no app: quem é a conversa dele, o nível e as mudanças que ele
// pediu. As regras são do daemon; aqui só se lê e se manda a resposta do usuário.
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api, type AssistantAction, type AssistantLevel, type AssistantSettings, type Task } from "@/api";
import { invalidatePlannedWork } from "@/lib/planned-work";
import { upsertTask } from "@/lib/daemon/task-sync";

/** A meta que só o token mestre grava e que faz de um chat a conversa do assistente. */
export const ASSISTANT_ROLE = "assistant.role";
export const ASSISTANT_CONVERSATION = "conversation";
export const ASSISTANT_LEVEL = "assistant.level";
/** Valor do seletor de pasta do novo chat que abre o assistente, sem projeto. */
export const ASSISTANT_FOLDER = "@assistant";
export const PLAN_REQUEST = "assistant.coordinate";

// Antes da marca persistente só o texto anexado pelo formulário identificava o pedido.
const previousRequests = [
  "Proponha um plano isolado para minha aprovação. Divida o objetivo em tarefas com critérios de aceite, delegue em paralelo o que for independente, supervisione as correções e verifique a integração com testes autorizados. Pergunte o que faltar.",
  "Propose an isolated plan for my approval. Break the goal into tasks with acceptance criteria, delegate independent work in parallel, supervise corrections and verify the integrated result with authorized tests. Ask me about any missing details.",
];

export function requestsPlan(task: Task) {
  return !task.parent_id && isAssistantConversation(task) && (task.meta?.[PLAN_REQUEST] === "1"
    || previousRequests.some(suffix => task.prompt.trimEnd().endsWith(suffix)));
}

export function proposalPhase(task: Task, actions: AssistantAction[]) {
  const plans = actions.filter(a => a.tool === "task_delegate" && a.arguments && typeof a.arguments === "object" && ("work_id" in a.arguments && !!a.arguments.work_id || "plan" in a.arguments && Array.isArray(a.arguments.plan) && a.arguments.plan.length > 0));
  if (plans.some(a => a.state === "pending")) return "pending";
  if (plans.length || !requestsPlan(task) || task.closed_at || task.status === "cancelled") return null;
  if (task.status === "queued" || task.status === "running") return "preparing";
  return "missing";
}

export const ASSISTANT_KEY = ["assistant"] as const;
export const assistantActionsKey = (taskId: string) => ["assistant-actions", taskId] as const;

/** Na conversa aberta por `@assistente`: subtarefa de quem chamou, com o alcance de um projeto. */
export const ASSISTANT_SCOPED = "scoped";
/** Na conversa que chamou o assistente: há pedidos dele para mostrar ali. */
export const ASSISTANT_ASKED = "assistant.asked";

/** A tarefa é uma conversa do assistente: a aberta pelo chat (sem mãe) ou a chamada de outra conversa. */
export const isAssistantConversation = (task: Pick<Task, "meta" | "parent_id">) => {
  const role = task.meta?.[ASSISTANT_ROLE];
  return task.parent_id ? role === ASSISTANT_SCOPED : role === ASSISTANT_CONVERSATION;
};

/** A conversa mostra pedidos do assistente: os dela, ou os das conversas dele que ela abriu. */
export const showsAssistantActions = (task: Pick<Task, "meta" | "parent_id">) =>
  isAssistantConversation(task) || task.meta?.[ASSISTANT_ASKED] != null;

/** O pedido de uma mensagem que começa com `@assistente` (ou `@assistant`); `null` se ela não chama o assistente. */
export function assistantMention(text: string): string | null {
  const found = /^@(assistente|assistant)(?=\s|$)/i.exec(text.trimStart());
  return found ? text.trimStart().slice(found[0].length).trim() : null;
}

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

/**
 * A resposta do usuário a um pedido pendente. `taskId` é a conversa cuja lista está na tela; o pedido pode ser de
 * uma conversa do assistente que ela abriu, então a resposta vai para a conversa do próprio pedido.
 */
export function useDecideAssistantAction(taskId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: ["assistant-decide", taskId],
    mutationFn: ({ action, approve }: { action: AssistantAction; approve: boolean }) =>
      api.decideAssistantAction(action.task_id, action.id, approve),
    onSuccess: (action: AssistantAction) => {
      qc.setQueryData<AssistantAction[]>(assistantActionsKey(taskId), (list) => list?.map((a) => (a.id === action.id ? action : a)));
      if (action.tool === "task_delegate") void invalidatePlannedWork(qc);
    },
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
