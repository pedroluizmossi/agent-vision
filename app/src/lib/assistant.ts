// O assistente que controla o agent-vision (ADR 0039) no app: quem é a conversa dele, o nível e as mudanças que ele
// pediu. As regras são do daemon; aqui só se lê e se manda a resposta do usuário.
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { api, type AssistantAction, type AssistantLevel, type AssistantSettings, type PendingApproval, type PlannedWorkItem, type PlanProposalEdit, type Task } from "@/api";
import { invalidatePlannedWork } from "@/lib/planned-work";
import { upsertTask } from "@/lib/daemon/task-sync";

/** A meta que só o token mestre grava e que faz de um chat a conversa do assistente. */
export const ASSISTANT_ROLE = "assistant.role";
export const ASSISTANT_CONVERSATION = "conversation";
export const ASSISTANT_LEVEL = "assistant.level";
export const ASSISTANT_LEVELS: AssistantLevel[] = ["full", "ask"];
/** Valor do seletor de pasta do novo chat que abre o assistente, sem projeto. */
export const ASSISTANT_FOLDER = "@assistant";
/** O pedido de plano ao Assistente, de antes da orquestração direta. As conversas que já o têm continuam valendo. */
export const PLAN_REQUEST = "assistant.coordinate";
/** A meta que só o token mestre grava e que faz de um chat uma orquestração direta (ADR 0076). */
export const ORCHESTRATION_ROLE = "orchestration.role";
export const DIRECT_ORCHESTRATION = "direct";
/** O perfil escolhido no envio: a aprovação o copia para o plano. */
export const ORCHESTRATION_PROFILE = "orchestration.profile";
/** As ferramentas que registram um plano: a do Assistente e a da orquestração direta. */
const PLAN_PROPOSE = "plan_propose";
const PLAN_TOOLS = ["task_delegate", PLAN_PROPOSE];

/** A conversa propõe o plano e o coordena ela mesma, sem um Assistente acima. */
export const isDirectOrchestration = (task: Pick<Task, "meta" | "parent_id">) =>
  !task.parent_id && task.meta?.[ORCHESTRATION_ROLE] === DIRECT_ORCHESTRATION;

/** A orquestração direta ainda não tem plano aprovado: o daemon a mantém só leitura até lá. */
export const awaitsPlan = (task: Pick<Task, "meta" | "parent_id" | "autonomy">) =>
  isDirectOrchestration(task) && task.autonomy === "read_only";

// Antes da marca persistente só o texto anexado pelo formulário identificava o pedido.
const previousRequests = [
  "Proponha um plano isolado para minha aprovação. Divida o objetivo em tarefas com critérios de aceite, delegue em paralelo o que for independente, supervisione as correções e verifique a integração com testes autorizados. Pergunte o que faltar.",
  "Propose an isolated plan for my approval. Break the goal into tasks with acceptance criteria, delegate independent work in parallel, supervise corrections and verify the integrated result with authorized tests. Ask me about any missing details.",
];

export function requestsPlan(task: Task) {
  if (isDirectOrchestration(task)) return true;
  return !task.parent_id && isAssistantConversation(task) && (task.meta?.[PLAN_REQUEST] === "1"
    || previousRequests.some(suffix => task.prompt.trimEnd().endsWith(suffix)));
}

/** Os pedidos que propõem um plano ou delegam a execução de um. */
const planActions = (actions: AssistantAction[]) =>
  actions.filter(a => PLAN_TOOLS.includes(a.tool) && a.arguments && typeof a.arguments === "object" && ("work_id" in a.arguments && !!a.arguments.work_id || "plan" in a.arguments && Array.isArray(a.arguments.plan) && a.arguments.plan.length > 0));

/** A conversa trata de um plano: pediu um, tem uma proposta ou o pôs em execução. */
export const orchestrates = (task: Task, actions: AssistantAction[]) => requestsPlan(task) || planActions(actions).length > 0;

export function proposalPhase(task: Task, actions: AssistantAction[]) {
  const plans = planActions(actions);
  if (plans.some(a => a.state === "pending")) return "pending";
  if (plans.length || !requestsPlan(task) || task.closed_at || task.status === "cancelled") return null;
  if (task.status === "queued" || task.status === "running") return "preparing";
  return "missing";
}

/** As execuções que os planos aprovados nesta conversa abriram. Na orquestração direta é ela mesma. */
export const planLeads = (actions: AssistantAction[]) => [...new Set(actions.flatMap((a) => {
  if (!PLAN_TOOLS.includes(a.tool) || a.state !== "done" || !a.result) return [];
  try {
    const result = JSON.parse(a.result) as { id?: unknown; work_id?: unknown };
    return result.work_id && typeof result.id === "string" ? [result.id] : [];
  } catch { return []; }
}))];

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

/** A execução de um bot que nenhuma conversa pediu: o que ela não faz sozinha vira um pedido ao usuário (ADR 0109). */
export const isBotRun = (task: Pick<Task, "meta" | "parent_id">) => !task.parent_id && !!task.meta?.["bot.id"];

/** A conversa mostra pedidos: os dela (do assistente, da orquestração direta ou de um bot), ou os das conversas dele que ela abriu. */
export const showsAssistantActions = (task: Pick<Task, "meta" | "parent_id">) =>
  isAssistantConversation(task) || isDirectOrchestration(task) || isBotRun(task) || task.meta?.[ASSISTANT_ASKED] != null;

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

/**
 * De quanto em quanto tempo uma lista com pedido pendente é relida. O barramento avisa o pedido novo e a resposta, mas não o
 * vencimento: quem o decide é o daemon, quando a lista é lida.
 */
export const PENDING_RECHECK_MS = 60_000;

export function useAssistantActions(taskId: string, enabled: boolean) {
  return useQuery({
    queryKey: assistantActionsKey(taskId),
    queryFn: () => api.assistantActions(taskId),
    enabled,
    refetchInterval: (query) => (query.state.data?.some((action) => action.state === "pending") ? PENDING_RECHECK_MS : false),
  });
}

export const APPROVALS_KEY = ["approvals"] as const;

/**
 * O que espera o clique do usuário em qualquer conversa aberta, a mais nova primeiro. Sem `recheck`, só acompanha o cache: cada
 * componente que relê tem o próprio relógio.
 */
export function usePendingApprovals({ enabled = true, recheck = true } = {}) {
  return useQuery({
    queryKey: APPROVALS_KEY,
    queryFn: () => api.approvals(),
    staleTime: 5_000,
    enabled,
    refetchInterval: (query) => (recheck && query.state.data?.length ? PENDING_RECHECK_MS : false),
  });
}

/** As mudanças que mexem no trabalho de uma tarefa isolada. */
const WORKTREE_TOOLS = ["worktree_merge", "worktree_discard", "pull_publish"];

/** A tarefa cuja worktree o pedido mescla, publica ou joga fora. */
export const requestedWorktree = (action: AssistantAction): string | null =>
  WORKTREE_TOOLS.includes(action.tool) ? (action.arguments as { id?: string } | null)?.id ?? null : null;

/** As tarefas que já têm a linha de um pedido: quem pediu e a dona da worktree. A entrega delas não aparece de novo para revisar. */
export const coveredByRequests = (approvals: PendingApproval[]) =>
  new Set(approvals.flatMap(({ task, actions }) => [task.id, ...actions.flatMap((action) => requestedWorktree(action) ?? [])]));

/**
 * A mudança da tarefa pode ter resolvido um pedido: o que ele queria aconteceu por outro caminho (mesclar pela Revisão, reenviar), ou quem
 * pediu foi encerrada. Quem diz se ele ainda vale é o daemon.
 */
export function mayCloseRequest(before: Task | undefined, task: Task, approvals: PendingApproval[] | undefined): boolean {
  const known = before ?? approvals?.find((item) => item.task.id === task.id)?.task;
  const state = (one: Task) => [one.worktree?.state, one.closed_at, one.status === "cancelled"].join();
  return known ? state(known) !== state(task) : !!task.retry_of;
}

/** O aviso do barramento (`assistant_actions`) relê a lista da conversa e a do que espera o usuário. */
export const invalidateAssistantActions = (qc: QueryClient, taskId: string) => Promise.all([
  qc.invalidateQueries({ queryKey: assistantActionsKey(taskId) }),
  qc.invalidateQueries({ queryKey: APPROVALS_KEY }),
]);

/** O pedido de um bot que apareceu entre as duas leituras. O do assistente não conta: quem pediu está na conversa dele. */
export function freshBotRequest(before: PendingApproval[] | undefined, after: PendingApproval[] | undefined, taskId: string) {
  const item = before && after?.find(({ task }) => task.id === taskId);
  if (!item || !isBotRun(item.task)) return null;
  const known = new Set(before.flatMap(({ actions }) => actions.map((action) => action.id)));
  const action = item.actions.find((one) => !known.has(one.id));
  return action ? { task: item.task, action } : null;
}

/**
 * A resposta do usuário a um pedido pendente. `taskId` é a conversa cuja lista está na tela; o pedido pode ser de
 * uma conversa do assistente que ela abriu, então a resposta vai para a conversa do próprio pedido. Os avisos ficam aqui,
 * e não em quem chama: o cartão sai da tela assim que o pedido é respondido.
 */
export function useDecideAssistantAction(taskId: string) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  return useMutation({
    mutationKey: ["assistant-decide", taskId],
    mutationFn: ({ action, approve }: { action: AssistantAction; approve: boolean }) =>
      approve && isPlanProposal(action)
        ? api.decideAssistantAction(action.task_id, action.id, approve, planVersion(action))
        : api.decideAssistantAction(action.task_id, action.id, approve),
    onSuccess: (action: AssistantAction) => {
      qc.setQueryData<AssistantAction[]>(assistantActionsKey(taskId), (list) => list?.map((a) => (a.id === action.id ? action : a)));
      qc.setQueryData<PendingApproval[]>(APPROVALS_KEY, (list) => list
        ?.map((item) => ({ ...item, actions: item.actions.filter((a) => a.id !== action.id) }))
        .filter((item) => item.actions.length > 0));
      if (PLAN_TOOLS.includes(action.tool)) void invalidatePlannedWork(qc);
      if (action.state === "failed") void toast.error(t("assistant.executeError"), { description: action.result });
    },
    onError: (e) => void toast.error(t("assistant.decideError"), { description: e.message }),
    // Pedido já respondido em outra janela, ou vencido: a lista diz como ficou.
    onSettled: () => invalidateAssistantActions(qc, taskId),
  });
}

/** O pedido é a proposta de um plano: há itens para mostrar. */
export function isPlanProposal(action: AssistantAction): boolean {
  const proposal = action.arguments as { plan?: unknown[] } | null;
  return PLAN_TOOLS.includes(action.tool) && !!proposal?.plan?.length;
}

/** Quantas vezes o usuário editou a proposta: o daemon recusa quem responde a uma versão antiga. */
export const planVersion = (action: AssistantAction) => (action.arguments as { version?: number } | null)?.version ?? 0;

/** A proposta de um plano novo que ainda espera resposta: só ela se edita e se aceita por item. */
export const isOpenProposal = (action: AssistantAction) =>
  isPlanProposal(action) && action.state === "pending" && (action.arguments as { new_plan?: boolean }).new_plan === true;

/** Os itens da proposta, separados pelo aceite do usuário. O assistente só muda os que faltam. */
export function proposalItems(action: AssistantAction) {
  const { plan = [], accepted = [] } = action.arguments as { plan?: Pick<PlannedWorkItem, "id" | "title">[]; accepted?: string[] };
  return { total: plan.length, accepted: new Set(accepted), missing: plan.filter((item) => !accepted.includes(item.id)) };
}

/** Uma mudança na proposta. A lista é relida até na falha: ela pode ter mudado em outra janela ou pelo assistente. */
function useProposalChange<T>(mutationFn: (input: T) => Promise<AssistantAction>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn,
    // O pedido pode estar na lista da conversa dele e na de quem chamou o assistente.
    onSuccess: (saved: AssistantAction) => qc.setQueriesData<AssistantAction[]>({ queryKey: ["assistant-actions"] },
      (list) => list?.map((a) => (a.id === saved.id ? saved : a))),
    onSettled: () => qc.invalidateQueries({ queryKey: ["assistant-actions"] }),
  });
}

/** Edita um item da proposta. O que o usuário escreve conta como aceito. */
export const useEditPlanItem = (action: AssistantAction) =>
  useProposalChange(({ item, edit }: { item: string; edit: PlanProposalEdit }) => api.editPlanProposal(action.task_id, action.id, item, edit));

/** Aceita um item da proposta, ou desfaz o aceite. */
export const useAcceptPlanItem = (action: AssistantAction) =>
  useProposalChange(({ item, accepted }: { item: string; accepted: boolean }) =>
    api.acceptPlanItem(action.task_id, action.id, item, planVersion(action), accepted));

/** Põe a conversa num nível só dela, ou a devolve ao padrão. */
export function useSetConversationLevel(taskId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (level: AssistantLevel | null) => api.setAssistantConversationLevel(taskId, level),
    onSuccess: (task: Task) => upsertTask(qc, task),
  });
}
