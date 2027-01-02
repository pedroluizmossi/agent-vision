import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError, isSettled, type AgentKind, type AnnotateBody, type ContinueSessionInput, type ConversationLink, type IntegrationProvider, type Task, type TaskSummary, type MessageOptions, type PermissionAnswer, type SuggestionAction, type TaskSubmission } from "@/api";
import { refreshTaskCommands } from "@/lib/command-results";
import { clearDraft, taskDraftScope } from "@/lib/drafts";
import { forgetDrafts } from "@/lib/file-drafts";
import { forgetWorkspace } from "@/lib/task-workspace";
import { CONVERSATION_META } from "@/lib/project-conversation";
import { CHAT_SUBTASKS, USER_CHATS, isChatSubtask } from "@/lib/chats";
import { keys } from "./cache";
import { useRemoteConversation } from "./remote-conversation";
import { dashboardQuery } from "./tasks";
import { upsertTask, removeTask, addTask } from "./task-sync";

export function useContinueSession() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ agent, sessionId, to, ...input }: ContinueSessionInput & { agent: AgentKind; sessionId: string }) =>
      api.continueSession(agent, sessionId, { ...input, ...(to && to !== agent ? { to } : {}) }),
    onSuccess: (task) => {
      addTask(qc, task);
      // A sessão passa a dizer de qual conversa é (`task_id`).
      void qc.invalidateQueries({ queryKey: ["local-sessions"] });
    },
  });
}

/** Vincula a tarefa a um item de origem (`null`: desvincula). Os selos dos itens contam as tarefas pela origem. */
export function useSetTaskSource() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, item }: { id: string; item: { provider: IntegrationProvider; id: string } | null }) =>
      item ? api.setTaskSource(id, item.provider, item.id) : api.clearTaskSource(id),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useTaskRelated() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, item, add }: { id: string; item: { provider: IntegrationProvider; id: string }; add: boolean }) =>
      (add ? api.addTaskRelated : api.removeTaskRelated)(id, item.provider, item.id),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useCloseTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, closed }: { id: string; closed: boolean }) => api.closeTask(id, closed),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useAnnotateTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: { id: string } & AnnotateBody) => api.annotateTask(id, body),
    onSuccess: (task, body) => {
      upsertTask(qc, task);
      if (body.labels) void qc.invalidateQueries({ queryKey: keys.labels });
    },
  });
}

/** Etiquetas em uso, com contagem; atualizadas quando o app muda as etiquetas de uma tarefa. */
export function useLabels() {
  return useQuery({ queryKey: keys.labels, queryFn: () => api.labels(), staleTime: 30_000 });
}

export function useSubmitTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (spec: TaskSubmission) => api.submit(spec),
    onSuccess: (task, spec) => {
      addTask(qc, task);
      if (spec.work_id) void qc.invalidateQueries({ queryKey: ["planned-work"] });
    },
  });
}

/** Quantas conversas do projeto a tela lê (as mais recentes); a escolha da mostrada é do app. */
const CONVERSATIONS = 20;

/** As conversas do projeto com o coordenador, pela marca em `meta`; o WebSocket as mantém em dia. */
export function useProjectConversations(projectId: string) {
  return useQuery({
    queryKey: keys.conversations(projectId),
    queryFn: () => api.tasks(CONVERSATIONS, undefined, { project: projectId, roots: true, meta: { ...CONVERSATION_META } }),
  });
}

/** Os chats do usuário (`lib/chats.ts`), dos mais recentes, de todos os projetos. */
export function useChats(enabled = true, project?: string) {
  return useQuery({ queryKey: project ? ["scoped", "chats", project] : keys.chats,
    queryFn: () => api.tasks(30, undefined, { ...USER_CHATS, ...(project ? { project } : {}) }), enabled });
}

/** Quantos chats a lista de um projeto traz de uma vez. */
const PROJECT_CHATS = 100;

/** Os chats do usuário na pasta de um projeto, filtrados pelo daemon. */
export function useProjectChats(projectId: string) {
  return useQuery({
    queryKey: keys.projectChats(projectId),
    queryFn: () => api.tasks(PROJECT_CHATS, undefined, { ...USER_CHATS, project: projectId }),
  });
}

/** Quantas subtarefas de chats o app acompanha: as mais novas, de todos os projetos numa consulta só. */
const RECENT_CHAT_SUBTASKS = 200;

const onlySubtasks = (tasks: Task[]) => tasks.filter(isChatSubtask);

/** As subtarefas recentes dos chats do usuário, para a lateral e o "Aguardando você". */
export function useChatSubtasks() {
  return useQuery({ queryKey: keys.chatSubtasks, queryFn: () => api.tasks(RECENT_CHAT_SUBTASKS, undefined, CHAT_SUBTASKS), select: onlySubtasks });
}

/** As conversas do usuário ainda em andamento, de todos os projetos: o recorte do Início as traz inteiras. */
export function useActiveChats() {
  return useQuery({ ...dashboardQuery, select: activeChats });
}

const activeChats = (rows: TaskSummary[]) => rows.filter((row) => row.chat && !isSettled(row.status));

export function usePromoteChat() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.promoteChat(id),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useRetryTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.retry(id),
    onSuccess: (task) => addTask(qc, task),
  });
}

/** A árvore de delegação a que a tarefa pertence (só ela mesma, se ninguém delegou nada). */
export function useTaskTree(task: Task) {
  return useQuery({
    queryKey: keys.tree(task.root_id ?? task.id),
    queryFn: () => api.taskTree(task.id),
  });
}

/** Continua a conversa (ou põe a mensagem na fila, com `queue`). */
export function useSendMessage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, text, ...options }: { id: string; text: string } & MessageOptions) => api.sendMessage(id, text, options),
    onSuccess: (task, { id }) => {
      upsertTask(qc, task);
      void refreshTaskCommands(qc, id);
    },
  });
}

/**
 * Responde a uma pergunta do agent: a registrada, pelo número; a do fim do turno (`number` nulo), com uma mensagem comum.
 * `option` é a letra; `text`, a resposta escrita ou o texto da opção. O resto acompanha a resposta escrita.
 */
export function useAnswerQuestion() {
  const qc = useQueryClient();
  const remote = useRemoteConversation();
  return useMutation({
    mutationFn: ({ id, number, option, text, ...options }: { id: string; number: number | null; option?: string; text: string } & Omit<MessageOptions, "queue">): Promise<Task | null> =>
      remote ? remote(number == null ? { type: "message", text } : { type: "answer", number, ...(option ? { option } : { text }) }).then(() => null)
      : number == null ? api.sendMessage(id, text, options) : api.answerQuestion(id, number, option ? { option } : { text, ...options }),
    onSuccess: (task, { id }) => {
      if (!task) return;
      upsertTask(qc, task);
      void refreshTaskCommands(qc, id);
    },
  });
}

/** Fecha sem responder uma pergunta que o agent registrou. */
export function useIgnoreQuestion() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, number }: { id: string; number: number }) => api.ignoreQuestion(id, number),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

/** O que fazer com uma tarefa que o agent sugeriu. "Fazer aqui" é uma mensagem: os comandos pendentes vão com ela. */
export function useResolveSuggestion() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, number, action }: { id: string; number: number; action: SuggestionAction }) => api.resolveSuggestion(id, number, action),
    onSuccess: (task, { id }) => {
      upsertTask(qc, task);
      void refreshTaskCommands(qc, id);
    },
  });
}

/** A conversa parada no limite do plano continua sozinha quando ele renovar. */
export function useAskLimitResume() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: (id: string) => api.askLimitResume(id), onSuccess: (task) => upsertTask(qc, task) });
}

/** A conversa parada no limite do plano não continua mais sozinha. */
export function useCancelLimitResume() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: (id: string) => api.cancelLimitResume(id), onSuccess: (task) => upsertTask(qc, task) });
}

export function useUnqueueMessage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, item }: { id: string; item: string }) => api.unqueueMessage(id, item),
    onSuccess: (task, { id }) => {
      upsertTask(qc, task);
      void refreshTaskCommands(qc, id);
    },
  });
}

/** Não mexe no cache: o comando aparece no segundo plano pelo barramento. */
export function useMoveToBackground() {
  return useMutation({ mutationFn: (id: string) => api.moveToBackground(id) });
}

/** "Enviar agora" e mudar a ordem das mensagens da fila (`to` presente). */
export function useQueueAction() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, item, to }: { id: string; item: string; to?: number }) =>
      to === undefined ? api.sendQueuedNow(id, item) : api.moveQueued(id, item, to),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

/**
 * Responde um pedido de permissão. Não mexe no cache: a decisão volta pelo barramento como `permission_decision`,
 * e é ela que fecha o cartão na conversa.
 */
export function useAnswerPermission() {
  const remote = useRemoteConversation();
  return useMutation({
    mutationFn: ({ id, requestId, answer }: { id: string; requestId: string; answer: PermissionAnswer }): Promise<unknown> =>
      remote ? remote({ type: "permission", request_id: requestId, body: { ...answer } }) : api.answerPermission(id, requestId, answer),
  });
}

/**
 * Os limites da sessão viva do Claude Code (`limits` de `GET /api/system`): o teto de processos (0: desligada) e o
 * prazo de um pedido de permissão. Lidos uma vez; `undefined` enquanto não chegam ou num daemon antigo.
 */
export function useLiveLimits(enabled = true) {
  // Os prazos deste daemon não valem na conversa de outra máquina.
  const remote = !!useRemoteConversation();
  const { data } = useQuery({ queryKey: ["system"], queryFn: () => api.system(), retry: false, staleTime: Infinity, enabled: enabled && !remote });
  if (remote) return {};
  return { sessions: data?.limits?.live_sessions, permissionTimeoutSecs: data?.limits?.permission_timeout_secs };
}

/** Entregas de subtarefas da tarefa; releem a cada mudança dela. Só a tarefa aberta pede, sem polling. */
export function useDeliveries(id: string, enabled: boolean) {
  return useQuery({ queryKey: keys.deliveries(id), queryFn: () => api.deliveries(id), enabled, retry: false });
}

export function useRetryDeliveries() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.retryDeliveries(id),
    onSuccess: (list, id) => qc.setQueryData(keys.deliveries(id), list),
  });
}

/** As esperas abertas da conversa. O barramento avisa quando mudam (`task_watches`). */
export function useWatches(id: string, enabled: boolean) {
  return useQuery({ queryKey: keys.watches(id), queryFn: () => api.watches(id), enabled, retry: false });
}

export function useCancelWatch(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (watch: string) => api.cancelWatch(id, watch),
    onSuccess: (list) => qc.setQueryData(keys.watches(id), list),
    // Ela pode ter saído no meio do clique: a lista de agora diz o que ficou.
    onError: () => void qc.invalidateQueries({ queryKey: keys.watches(id) }),
  });
}

export function useCancelTask() {
  return useMutation({ mutationFn: (id: string) => api.cancel(id) });
}

/** O daemon não sabe de que commit a tarefa parte agora. */
export const isStartUnknown = (error: unknown) => error instanceof ApiError && error.code === "start_unknown";

// A worktree muda por fora do daemon (o agent, um terminal): relê sempre que a revisão abre. Sem saber de onde ela
// parte, o diff que ficou no cache é contra a base antiga: ninguém o recebe.
export function useTaskReview(
  id: string,
  enabled: boolean,
  staleTime = 0,
  refetchInterval?: number | false,
  scope: "all" | "last_turn" = "all",
) {
  const query = useQuery({
    queryKey: scope === "last_turn" ? [...keys.review(id), "last_turn"] : keys.review(id),
    queryFn: () => (scope === "last_turn" ? api.taskReview(id, scope) : api.taskReview(id)),
    enabled,
    staleTime,
    refetchInterval,
    retry: false,
  });
  return isStartUnknown(query.error) ? { ...query, data: undefined } as typeof query : query;
}

// A pasta do projeto muda por fora (agents, editor, terminal): relê enquanto o painel está aberto.
export function useProjectChanges(id: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.changes(id),
    queryFn: () => api.projectChanges(id),
    enabled,
    refetchInterval: enabled ? 4000 : false,
    retry: false,
  });
}

/** O que o merge de cada worktree encontraria; as pastas mudam por fora, então relê enquanto a janela está aberta. */
export function useWorktreeChecks(enabled = true) {
  return useQuery({ queryKey: keys.worktreeChecks, queryFn: api.worktreeChecks, staleTime: 0, refetchInterval: 30_000, enabled });
}

export function useMergeWorktree() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.mergeWorktree(id),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

/** Abrir ou atualizar o pull request da tarefa, consultar o CI e mandar as falhas ao agent (ADR 0038). */
export function useTaskPull() {
  const qc = useQueryClient();
  const run = (fn: (id: string) => Promise<Task>) => (id: string) => fn(id).then((task) => { upsertTask(qc, task); return task; });
  return {
    publish: (id: string, options?: Parameters<typeof api.publishTaskPull>[1]) =>
      run((task) => (options ? api.publishTaskPull(task, options) : api.publishTaskPull(task)))(id)
      .catch((error) => {
        void qc.invalidateQueries({ queryKey: ["pullCandidates", id] });
        throw error;
      }),
    edit: (id: string, change: Parameters<typeof api.editTaskPull>[1]) => run((task) => api.editTaskPull(task, change))(id),
    refresh: run(api.refreshTaskPull),
    fix: run(api.fixTaskPull),
  };
}

/** Ligar, tirar e consultar os PRs e as issues da conversa (ADR 0069). */
export function useTaskLinks(id: string) {
  const qc = useQueryClient();
  const onSuccess = (task: Task) => upsertTask(qc, task);
  return {
    add: useMutation({ mutationFn: (url: string) => api.addLink(id, url), onSuccess }),
    remove: useMutation({ mutationFn: (link: ConversationLink) => api.removeLink(id, link), onSuccess }),
    refresh: useMutation({ mutationFn: () => api.refreshLinks(id), onSuccess }),
  };
}

export function usePullLink(task: Task) {
  const qc = useQueryClient();
  const candidates = useQuery({
    queryKey: ["pullCandidates", task.id, task.turns, task.pull?.number, task.title],
    queryFn: () => api.taskPullCandidates(task.id),
    retry: false,
    staleTime: 30_000,
  });
  const link = useMutation({
    mutationFn: (reference: string) => api.linkTaskPull(task.id, reference),
    onSuccess: (saved) => upsertTask(qc, saved),
  });
  return { candidates, link };
}

export function useDiscardWorktree() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.discardWorktree(id),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useDeleteTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteTask(id),
    onSuccess: (_, id) => {
      removeTask(qc, id);
      forgetWorkspace(id);
      forgetDrafts({ kind: "task", id });
      clearDraft(taskDraftScope(id));
    },
  });
}
