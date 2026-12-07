import { useEffect, useState } from "react";
import i18next from "i18next";
import {
  QueryClient,
  infiniteQueryOptions,
  notifyManager,
  queryOptions,
  useInfiniteQuery,
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
  type InfiniteData,
} from "@tanstack/react-query";
import { notifyApproval, notifyCostAlert, notifyTaskFinished, notifyWorkItemChanges } from "@/lib/notify";
import {
  ApiError,
  api,
  isIdle,
  isSettled,
  type AgentKind,
  type AgentLogin,
  type AnnotateBody,
  type Autonomy,
  type BusMessage,
  type IntegrationProvider,
  type IntegrationSettings,
  type PresetInput,
  type ProjectDefaults,
  type TemplateInput,
  type Project,
  type Task,
  type TaskEvent,
  type TaskPartial,
  type MessageOptions,
  type PermissionAnswer,
  type TaskSubmission,
  type UsageSource,
  type UsageForecastParams,
} from "@/api";
import { COMMS_KEY } from "@/lib/comms";
import { itemHome } from "@/lib/work-item-sources";
import { itemRefs, type ItemSource } from "@/lib/work-items";
import { invalidateSessions } from "@/lib/session-sync";
import { codexFileChanges } from "@/lib/work-summary";
import { JOURNAL_KEY } from "@/lib/journal";
import { trackStartedJob, upsertJob, useJobTransitions } from "@/lib/jobs";
import { BOTS_KEY } from "@/lib/docbot";
import { PLUGINS_KEY } from "@/lib/plugins";
import { applyWorkWatch, changeText } from "@/lib/work-watch";
import { SERVICES_KEY, invalidateServiceSuggestions } from "@/lib/services";
import { useUserSettings } from "@/lib/settings-context";
import { columnOf, columnQuery, matchesBoard, toTaskFilter, type BoardFilter, type Column } from "@/lib/board";
import { upsertLimits } from "@/lib/limits";
import { forgetWorkspace } from "@/lib/task-workspace";
import { CONVERSATION_META, isProjectConversation } from "@/lib/project-conversation";
import { isUserChat, USER_CHATS } from "@/lib/chats";
import type { AgentLimits, ClaudeAccountsSetting, LabelRule } from "@/api";
import type { CacheTtl } from "@/api";
import type { BotInput, BotLinkInput, BotRunInput, Recurrence, RequestDetail, ScheduleInput } from "@/api";
import { LINKS_KEY } from "@/lib/bots";
import { SCHEDULES_KEY } from "@/lib/schedules";

export const queryClient = new QueryClient({
  defaultOptions: {
    // O WebSocket mantém o cache em dia; refetch só ao reconectar.
    queries: { staleTime: Infinity, refetchOnWindowFocus: false, retry: 1 },
  },
});

export const TASK_PAGE = 50;
/** Cartões por página em cada coluna do quadro. */
export const BOARD_PAGE = 30;
/** Eventos recentes lidos para mostrar a atividade de uma tarefa rodando. */
/** Eventos recentes por tarefa no mural: cabe o cartão em foco, que mostra até 80 linhas. */
const ACTIVITY_TAIL = 200;

export const keys = {
  agents: ["agents"] as const,
  tasks: ["tasks"] as const,
  task: (id: string) => ["task", id] as const,
  counts: ["task-counts"] as const,
  worktreeChecks: ["worktree-checks"] as const,
  templates: ["templates"] as const,
  usage: (days: number, source: UsageSource = "tasks") => ["usage", days, source] as const,
  projects: ["projects"] as const,
  sessionFolders: ["session-folders"] as const,
  githubStatus: ["github-status"] as const,
  codeIndexSettings: ["code-index"] as const,
  codeIndex: (projectId: string) => ["code-index", "project", projectId] as const,
  events: (id: string) => ["events", id] as const,
  /** Resposta sendo gerada (`task_partial`); some quando chega um evento gravado depois dela. */
  partial: (id: string) => ["partial", id] as const,
  chats: ["chats"] as const,
  review: (id: string) => ["review", id] as const,
  git: (projectId: string) => ["git", projectId] as const,
  directories: (path: string) => ["directories", path] as const,
  changes: (projectId: string) => ["project-changes", projectId] as const,
  board: (filter: BoardFilter, column: Column, pageSize: number) => ["board", filter, column, pageSize] as const,
  boardCounts: (filter: BoardFilter) => ["board-counts", filter] as const,
  activity: (id: string) => ["activity", id] as const,
  integrationSettings: ["integration-settings"] as const,
  integrations: (projectId: string) => ["integrations", projectId] as const,
  workItems: (projectId: string, provider: IntegrationProvider, q: string, filters: WorkItemFilters = {}) =>
    ["work-items", projectId, provider, q, filters] as const,
  /** Tarefas que saíram dos itens da lista (selo da janela Work Items). */
  sourceTasks: (projectId: string, provider: IntegrationProvider, ids: readonly string[]) =>
    ["source-tasks", projectId, provider, ids] as const,
  workItem: (projectId: string, provider: IntegrationProvider, id: string) =>
    ["work-item", projectId, provider, id] as const,
  workItemStates: (projectId: string, provider: IntegrationProvider, id: string) =>
    ["work-item-states", projectId, provider, id] as const,
  presets: ["presets"] as const,
  favorites: ["favorite-prompts"] as const,
  labels: ["labels"] as const,
  /** Árvore de delegação, pela tarefa raiz. */
  tree: (root: string) => ["tree", root] as const,
  deliveries: (id: string) => ["deliveries", id] as const,
  limits: ["limits"] as const,
  /** Subtarefas recentes, para o quadro saber quais cartões têm subtarefas sem carregá-las nas colunas. */
  boardSubtasks: ["board-subtasks"] as const,
  /** Conversas do projeto com o coordenador (`lib/project-conversation.ts`). */
  conversations: (projectId: string) => ["project-conversations", projectId] as const,
  /** Chats do usuário abertos na pasta de um projeto (`lib/chats.ts`). */
  projectChats: (projectId: string) => ["project-chats", projectId] as const,
  /** Bot de documentação: tudo debaixo de `BOTS_KEY`, para uma mutação reler o bot inteiro. */
  bots: BOTS_KEY,
  bot: (id: string) => [...BOTS_KEY, id] as const,
  botRequests: (id: string) => [...BOTS_KEY, id, "requests"] as const,
  botPending: (id: string) => [...BOTS_KEY, id, "pending"] as const,
  botEvents: (id: string, request: string | null) => [...BOTS_KEY, id, "events", request] as const,
  botRequest: (id: string) => [...BOTS_KEY, "request", id] as const,
  botSummaries: [...BOTS_KEY, "summary"] as const,
  botRuns: (id: string) => [...BOTS_KEY, id, "runs"] as const,
  links: LINKS_KEY,
  schedules: SCHEDULES_KEY,
  scheduleRuns: (id: string, limit: number | null = null) => [...SCHEDULES_KEY, id, "runs", limit] as const,
  schedulePreview: (recurrence: Recurrence) => [...SCHEDULES_KEY, "preview", JSON.stringify(recurrence)] as const,
  scheduleAgenda: (days: number) => [...SCHEDULES_KEY, "agenda", days] as const,
};

type TaskPage = { tasks: Task[]; more: boolean };
type TaskPages = InfiniteData<TaskPage, string | undefined>;

export const agentsQuery = queryOptions({ queryKey: keys.agents, queryFn: () => api.agents() });

export const tasksQuery = infiniteQueryOptions({
  queryKey: keys.tasks,
  queryFn: async ({ pageParam }): Promise<TaskPage> => {
    const tasks = await api.tasks(TASK_PAGE, pageParam);
    return { tasks, more: tasks.length === TASK_PAGE };
  },
  initialPageParam: undefined as string | undefined,
  // Tarefas que chegam pelo WebSocket entram no começo da primeira página, então o
  // fim da última página com itens continua sendo o cursor certo.
  getNextPageParam: (last, pages) =>
    last.more ? pages.findLast((p) => p.tasks.length > 0)?.tasks.at(-1)?.id : undefined,
});

function flatten(data: TaskPages): Task[] {
  const seen = new Map<string, Task>();
  for (const page of data.pages) for (const task of page.tasks) seen.set(task.id, task);
  return [...seen.values()].sort((a, b) => b.created_at.localeCompare(a.created_at));
}

export const eventsQuery = (id: string) =>
  queryOptions({ queryKey: keys.events(id), queryFn: () => api.events(id) });

export function useTasks(enabled = true) {
  return useInfiniteQuery({ ...tasksQuery, select: flatten, enabled });
}

function cachedTask(qc: QueryClient, id: string) {
  return qc
    .getQueryData<TaskPages>(keys.tasks)
    ?.pages.flatMap((p) => p.tasks)
    .find((t) => t.id === id);
}

// Usa a lista quando a tarefa já foi carregada; senão busca só ela. `null` quando não existe.
export function useTask(id: string) {
  const qc = useQueryClient();
  return useQuery({
    queryKey: keys.task(id),
    queryFn: async () => {
      try {
        return await api.task(id);
      } catch (e) {
        if (e instanceof ApiError && e.status === 404) return null;
        throw e;
      }
    },
    initialData: () => cachedTask(qc, id),
    enabled: id !== "",
  });
}

/**
 * Contagens do topo e da lateral: só as tarefas principais, a menos que `countSubtasks` peça todas.
 * Fora do `UserSettingsContext` (o shell do app), quem chama passa a preferência.
 */
export function useTaskCounts(countSubtasks?: boolean) {
  const fromContext = useUserSettings().countSubtasks;
  const roots = !(countSubtasks ?? fromContext);
  return useQuery({
    queryKey: [...keys.counts, { roots }],
    queryFn: () => api.taskCounts(roots ? { roots: true } : {}),
  });
}

/** Uma coluna do quadro, paginada e filtrada pelo daemon. */
export function useBoardColumn(filter: BoardFilter, column: Column, pageSize = BOARD_PAGE) {
  return useInfiniteQuery({
    queryKey: keys.board(filter, column, pageSize),
    queryFn: async ({ pageParam }): Promise<TaskPage> => {
      const tasks = await api.tasks(pageSize, pageParam, { ...toTaskFilter(filter), ...columnQuery(column) });
      return { tasks, more: tasks.length === pageSize };
    },
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last, pages) =>
      last.more ? pages.findLast((p) => p.tasks.length > 0)?.tasks.at(-1)?.id : undefined,
    select: flatten,
  });
}

/** Quantas subtarefas recentes o quadro lê para achar as mães (o resto aparece ao passar o mouse). */
const BOARD_SUBTASKS = 200;

/** Subtarefas recentes (`roots=false`); daemon antigo traz todas, e quem usa olha só as que têm pai. */
export function useBoardSubtasks(enabled: boolean) {
  return useQuery({
    queryKey: keys.boardSubtasks,
    queryFn: () => api.tasks(BOARD_SUBTASKS, undefined, { roots: false }),
    enabled,
  });
}

/** Totais por coluna com o mesmo recorte do quadro. */
export function useBoardCounts(filter: BoardFilter, enabled = true) {
  return useQuery({
    queryKey: keys.boardCounts(filter),
    queryFn: () => api.taskCounts(toTaskFilter(filter)),
    enabled,
  });
}

/** Os eventos mais recentes da tarefa; o WebSocket acrescenta os novos. */
/** Últimos limites de uso dos planos; o WebSocket troca a linha do agent que informou de novo. */
export function useLimits() {
  return useQuery({ queryKey: keys.limits, queryFn: api.limits, staleTime: Infinity });
}

export function useTaskActivity(id: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.activity(id),
    queryFn: () => api.recentEvents(id, ACTIVITY_TAIL),
    enabled,
    retry: false,
  });
}

/** Busca de texto no daemon; vazia não consulta. Mantém o resultado anterior enquanto digita. */
export function useSearch(q: string) {
  const text = q.trim();
  return useQuery({
    queryKey: ["search", text],
    queryFn: ({ signal }) => api.search(text, 50, signal),
    enabled: text.length > 0,
    placeholderData: (previous) => previous,
    staleTime: 5_000,
  });
}

export function useToolUsage(days: number, source: UsageSource = "tasks") {
  return useQuery({
    queryKey: ["tool-usage", days, source],
    queryFn: () => (source === "tasks" ? api.toolUsage(days) : api.toolUsage(days, source)),
    placeholderData: (previous) => previous,
  });
}

export function useHourActivity(days: number, source: UsageSource = "tasks") {
  return useQuery({ queryKey: ["hour-activity", days, source], queryFn: () => api.hourActivity(days, source), placeholderData: (previous) => previous });
}

export function useCostliestTasks(days: number, limit: number, enabled = true) {
  return useQuery({
    queryKey: ["costliest-tasks", days, limit],
    queryFn: () => api.costliestTasks(days, limit),
    placeholderData: (previous) => previous,
    enabled,
  });
}

export function useUsage(days: number, source: UsageSource = "tasks") {
  return useQuery({
    queryKey: keys.usage(days, source),
    queryFn: () => (source === "tasks" ? api.usage(days) : api.usage(days, source)),
    placeholderData: (previous) => previous,
  });
}

/** Saúde do projeto; a chave começa com `usage` para reler junto com o uso quando uma tarefa termina. */
export function useProjectHealth(projectId: string, days: number, cost: "equivalent" | "spent") {
  return useQuery({
    queryKey: ["usage", "health", projectId, days, cost],
    queryFn: () => api.projectHealth(projectId, days, cost),
    placeholderData: (previous) => previous,
  });
}

/** Projeção do uso; a chave começa com `usage` para reler junto com o uso quando uma tarefa termina. */
export function useUsageForecast(params: UsageForecastParams | null) {
  return useQuery({
    queryKey: ["usage", "forecast", params],
    queryFn: () => api.usageForecast(params!),
    enabled: params != null,
    placeholderData: (previous) => previous,
    staleTime: 60_000,
  });
}

export function useProjects() {
  return useQuery({ queryKey: keys.projects, queryFn: api.projects });
}

// O git muda por fora do daemon (agents, editor, terminal): relê de tempos em tempos e ao focar.
// `live` desligado (projeto recolhido) lê uma vez e para de atualizar sozinho.
export function useProjectGit(projectId: string | undefined, live = true) {
  return useQuery({
    queryKey: keys.git(projectId ?? ""),
    queryFn: () => api.projectGit(projectId!),
    enabled: !!projectId,
    staleTime: 10_000,
    refetchInterval: live ? 30_000 : false,
    refetchOnWindowFocus: live,
    retry: false,
  });
}

/** Fontes de itens do projeto: GitHub pelo remote, Azure DevOps pela configuração ou pelo remote. */
export const projectIntegrationsQuery = (projectId: string) =>
  queryOptions({
    queryKey: keys.integrations(projectId),
    queryFn: () => api.projectIntegrations(projectId),
    staleTime: 5 * 60_000,
    retry: false,
  });

export function useProjectIntegrations(projectId: string | undefined) {
  return useQuery({ ...projectIntegrationsQuery(projectId ?? ""), enabled: !!projectId });
}

/** Filtros que trocam os da configuração só na consulta (janela Work Items). */
export type WorkItemFilters = { mine?: boolean; sprint?: boolean };

/** Issues ou work items abertos. O daemon guarda cada busca por um minuto. */
export function useWorkItems(
  projectId: string,
  provider: IntegrationProvider,
  q: string,
  enabled: boolean,
  filters: WorkItemFilters = {},
) {
  return useQuery({
    queryKey: keys.workItems(projectId, provider, q, filters),
    queryFn: ({ signal }) => api.workItems(projectId, provider, q, signal, filters),
    enabled,
    // A vigia do daemon avisa o que mudou (`lib/work-watch.ts`); a lista antiga fica na tela enquanto relê.
    staleTime: 5 * 60_000,
    gcTime: 30 * 60_000,
    retry: false,
    placeholderData: (previous) => previous,
  });
}

/** Lista e item de novo direto da CLI, sem a cópia de um minuto do daemon. */
export function useRefreshWorkItems() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ projectId, provider, q, filters }: {
      projectId: string;
      provider: IntegrationProvider;
      q: string;
      filters: WorkItemFilters;
    }) => api.workItems(projectId, provider, q, undefined, { ...filters, refresh: true }),
    onSuccess: (items, { projectId, provider, q, filters }) => {
      qc.setQueryData(keys.workItems(projectId, provider, q, filters), items);
      void qc.invalidateQueries({ queryKey: ["work-item", projectId, provider] });
    },
  });
}

/**
 * Tarefas que saíram dos itens `ids` ou os citam, em qualquer projeto: vários usam o mesmo board, e a tarefa
 * costuma rodar noutro. Uma fonte de plugin não tem endereço que diga isso e fica no projeto. O WebSocket mantém as que já estão aqui (ver
 * `upsertTask`); uma tarefa nova de um item faz a consulta rodar de novo.
 */
export const sourceTasksQuery = (projectId: string, source: ItemSource | undefined, ids: readonly string[]) => {
  const provider = source?.provider ?? "";
  const scope = source && itemHome(provider, source.url) ? { source_home: source.url } : { project: projectId };
  return queryOptions({
    queryKey: keys.sourceTasks(projectId, provider, ids),
    queryFn: () => api.tasks(500, undefined, { ...scope, source: provider, source_ids: [...ids], source_related: true }),
    enabled: source !== undefined && ids.length > 0,
    staleTime: 60_000,
  });
};

export function useSourceTasks(projectId: string, source: ItemSource | undefined, ids: readonly string[]) {
  return useQuery({ ...sourceTasksQuery(projectId, source, ids), placeholderData: (previous) => previous });
}

export const workItemQuery = (projectId: string, provider: IntegrationProvider, id: string) =>
  queryOptions({
    queryKey: keys.workItem(projectId, provider, id),
    queryFn: () => api.workItem(projectId, provider, id),
    // Abrir o item lê ele de novo na fonte; o que estava guardado fica na tela até chegar.
    staleTime: 0,
    gcTime: 30 * 60_000,
    retry: false,
  });

/** Estados para os quais o item pode ir (só busca com `enabled`: o menu aberto). */
export function useWorkItemStates(projectId: string, provider: IntegrationProvider, id: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.workItemStates(projectId, provider, id),
    queryFn: () => api.workItemStates(projectId, provider, id),
    enabled,
    staleTime: 30_000,
    retry: false,
  });
}

/**
 * Muda o estado do item na origem e relê o item, os estados e as listas da fonte no projeto (o daemon
 * descarta as listas guardadas; o item pode mudar de coluna ou sair dela).
 */
export function useSetWorkItemState() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ projectId, provider, id, state }: {
      projectId: string;
      provider: IntegrationProvider;
      id: string;
      state: string;
    }) => api.setWorkItemState(projectId, provider, id, state),
    onSettled: (_data, _error, { projectId, provider, id }) => {
      void qc.invalidateQueries({ queryKey: keys.workItem(projectId, provider, id) });
      void qc.invalidateQueries({ queryKey: keys.workItemStates(projectId, provider, id) });
      void qc.invalidateQueries({ queryKey: ["work-items", projectId, provider] });
    },
  });
}

/** Configuração das integrações (tela de configurações) e onde estão `gh` e `az`. */
export function useIntegrationSettings(enabled: boolean) {
  return useQuery({ queryKey: keys.integrationSettings, queryFn: api.integrationSettings, enabled, retry: false });
}

export function useSaveIntegrationSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (settings: IntegrationSettings) => api.saveIntegrationSettings(settings),
    onSuccess: (settings) => {
      // O formulário volta a mostrar o cache ao salvar: com o valor gravado já nele, não pisca o antigo até o
      // refetch (e uma edição nesse intervalo não parte do valor velho).
      qc.setQueryData<Awaited<ReturnType<typeof api.integrationSettings>>>(keys.integrationSettings, (old) => old && { ...old, settings });
      void qc.invalidateQueries({ queryKey: keys.integrationSettings });
      // As fontes e as listas dos projetos dependem da configuração.
      void qc.invalidateQueries({ queryKey: ["integrations"] });
      qc.removeQueries({ queryKey: ["work-items"] });
    },
  });
}

export function useTaskEvents(id: string) {
  return useQuery(eventsQuery(id));
}

export function useAgents() {
  return useQuery(agentsQuery);
}

/** O shell que roda os comandos dos serviços (`shell` e `shell_kind` de `GET /api/system`); não muda com o
 * daemon no ar, então é lido uma vez. */
export function useDaemonShell() {
  const { data } = useQuery({ queryKey: ["system"], queryFn: () => api.system(), retry: false, staleTime: Infinity });
  return data?.shell_kind ? { program: data.shell ?? "", kind: data.shell_kind } : undefined;
}

/** Estado do daemon para a aba Sistema; relê enquanto ela estiver aberta. */
export function useSystem(enabled: boolean) {
  return useQuery({
    queryKey: ["system"],
    queryFn: () => api.system(),
    enabled,
    retry: false,
    refetchInterval: 5000,
  });
}

/** Saúde do daemon para a aba Sistema; relê enquanto ela estiver aberta. */
export function useHealth(enabled: boolean) {
  return useQuery({ queryKey: ["health"], queryFn: () => api.health(), enabled, retry: false, refetchInterval: 5000 });
}

/** Confere `gh`, `az` e o editor de verdade (chama as CLIs): só quando a aba abre ou ao pedir. */
export function useSystemTools(enabled: boolean) {
  return useQuery({ queryKey: ["system-tools"], queryFn: () => api.systemTools(), enabled, retry: false, staleTime: 5 * 60_000 });
}

/** Nome amigável de um modelo, se o catálogo da CLI já estiver em cache (não dispara a consulta). */
export function useModelName(kind: AgentKind, id: string | null | undefined) {
  const { data } = useModels(kind, false);
  return id ? data?.find((m) => m.id === id)?.name : undefined;
}

const modelsQuery = (kind: AgentKind) =>
  queryOptions({
    queryKey: ["models", kind],
    // Sem `signal`: com ele, o menu que fecha (ou o StrictMode, que remonta) no meio da carga a cancela, e o
    // trabalho da CLI se perde.
    queryFn: () => api.models(kind),
    // O daemon guarda o catálogo por 10 minutos; aqui basta não repetir a consulta à toa.
    staleTime: 5 * 60_000,
    // Buscar de novo abre a CLI (até uns 2 s): o catálogo velho fica e aparece na hora enquanto o novo vem.
    gcTime: Infinity,
    retry: false,
  });

export function useModels(kind: AgentKind, enabled: boolean) {
  return useQuery({ ...modelsQuery(kind), enabled });
}

/** Adianta o catálogo de modelos de uma CLI; não faz nada se ele já estiver em dia. */
export function usePrefetchModels() {
  const qc = useQueryClient();
  return (kind: AgentKind) => void qc.prefetchQuery(modelsQuery(kind));
}

function upsertTask(qc: QueryClient, task: Task) {
  const before = qc.getQueryData<Task | null>(keys.task(task.id)) ?? cachedTask(qc, task.id);
  // Chats ficam fora da lista (o daemon também os tira da lista e das contagens); só os do usuário vão às listas
  // de conversas.
  if (task.chat || before?.chat) {
    const mine = isUserChat(task);
    qc.setQueryData<Task[]>(keys.chats, (old) =>
      old && (mine ? [task, ...old.filter((t) => t.id !== task.id)] : old.filter((t) => t.id !== task.id)),
    );
    syncProjectChats(qc, task, mine);
  }
  qc.setQueryData<TaskPages>(keys.tasks, (old) => {
    if (!old) return old;
    if (task.chat) return withoutTask(old, task.id);
    let found = false;
    const pages = old.pages.map((page) => {
      const i = page.tasks.findIndex((t) => t.id === task.id);
      if (i === -1) return page;
      found = true;
      const tasks = page.tasks.slice();
      tasks[i] = task;
      return { ...page, tasks };
    });
    if (!found && pages[0]) pages[0] = { ...pages[0], tasks: [task, ...pages[0].tasks] };
    return { ...old, pages };
  });
  qc.setQueryData(keys.task(task.id), task);
  // Entregas: mudam com quem as espera e com a subtarefa que as produz.
  void qc.invalidateQueries({ queryKey: keys.deliveries(task.id) });
  if (task.parent_id) void qc.invalidateQueries({ queryKey: keys.deliveries(task.parent_id) });
  // Subtarefa nova ou que mudou: quem mostra a árvore relê.
  if (task.root_id) {
    void qc.invalidateQueries({ queryKey: keys.tree(task.root_id) });
    // A comunicação das tarefas vem da árvore de delegação: muda junto com ela.
    void qc.invalidateQueries({ queryKey: [COMMS_KEY], predicate: (q) => String(q.queryKey[2]).startsWith("task:") });
  }
  // Etiquetas mudaram: a contagem das colunas filtradas por etiqueta e a lista de etiquetas mudam junto.
  const relabeled = !!before && (before.labels ?? []).join("\n") !== (task.labels ?? []).join("\n");
  if (relabeled) void qc.invalidateQueries({ queryKey: keys.labels });
  syncBoard(qc, task, !before || columnOf(before) !== columnOf(task) || relabeled);
  if (task.parent_id) {
    qc.setQueryData<Task[]>(keys.boardSubtasks, (old) => old && [task, ...old.filter((t) => t.id !== task.id)]);
  }
  if (task.source || task.related?.length) syncSourceTasks(qc, task);
  syncConversations(qc, task);
  void qc.invalidateQueries({ queryKey: keys.counts });
  // O estado da execução muda o que o item planejado aceita (`blocked`).
  if (before && before.status !== task.status) void qc.invalidateQueries({ queryKey: ["planned-work"] });
  // Um turno que terminou provavelmente mexeu nos arquivos.
  if (isIdle(task.status)) {
    void qc.invalidateQueries({ queryKey: ["git"] });
    void qc.invalidateQueries({ queryKey: keys.worktreeChecks });
    void qc.invalidateQueries({ queryKey: ["usage"] });
    void qc.invalidateQueries({ queryKey: ["costliest-tasks"] });
  } else if (costChanged(before, task)) {
    // O daemon grava o uso a cada turno (`Runner::save_usage`) e publica a tarefa com o custo novo: só
    // então o uso das tarefas (o custo de hoje, a tela Uso) relê, não a cada evento da conversa.
    void qc.invalidateQueries({ queryKey: ["usage"], predicate: (q) => q.queryKey[2] === "tasks" });
  }
}

/** O custo da tarefa mudou em relação ao cache; sem a anterior no cache, vale ter algum custo. */
function costChanged(before: Task | null | undefined, task: Task): boolean {
  if (!before) return task.cost_usd != null || task.api_equivalent_usd != null;
  return before.cost_usd !== task.cost_usd || before.api_equivalent_usd !== task.api_equivalent_usd;
}

/** Troca a tarefa nas listas por item (de origem ou citado); se ela é nova num item listado, a lista relê. */
function syncSourceTasks(qc: QueryClient, task: Task) {
  for (const [key, tasks] of qc.getQueriesData<Task[]>({ queryKey: ["source-tasks"] })) {
    const [, , provider, ids] = key as ReturnType<typeof keys.sourceTasks>;
    if (!itemRefs(task).some((ref) => ref.provider === provider && ids.includes(ref.id))) continue;
    if (tasks?.some((t) => t.id === task.id)) {
      qc.setQueryData<Task[]>(key, tasks.map((t) => (t.id === task.id ? task : t)));
    } else {
      void qc.invalidateQueries({ queryKey: key, exact: true });
    }
  }
}

/**
 * Troca a conversa nas listas dos projetos, ou a tira de lá se perdeu a marca; uma conversa que a lista não tem
 * (nova, ou de outro projeto) faz a lista reler.
 */
function syncConversations(qc: QueryClient, task: Task) {
  const marked = isProjectConversation(task);
  for (const [key, tasks] of qc.getQueriesData<Task[]>({ queryKey: ["project-conversations"] })) {
    if (tasks?.some((t) => t.id === task.id)) {
      qc.setQueryData<Task[]>(key, marked ? tasks.map((t) => (t.id === task.id ? task : t)) : tasks.filter((t) => t.id !== task.id));
    } else if (marked) void qc.invalidateQueries({ queryKey: key, exact: true });
  }
}

/**
 * As conversas de cada projeto: a que já está numa lista é trocada ou sai dela; uma conversa nova faz a lista
 * ser relida, porque só o daemon sabe de qual projeto ela é (projetos aninhados ficam de fora do de cima).
 */
function syncProjectChats(qc: QueryClient, task: Task, mine: boolean) {
  for (const [key, tasks] of qc.getQueriesData<Task[]>({ queryKey: ["project-chats"] })) {
    if (tasks?.some((t) => t.id === task.id)) {
      qc.setQueryData<Task[]>(key, mine ? tasks.map((t) => (t.id === task.id ? task : t)) : tasks.filter((t) => t.id !== task.id));
    } else if (mine) void qc.invalidateQueries({ queryKey: key, exact: true });
  }
}

function removeTask(qc: QueryClient, id: string) {
  qc.setQueryData<TaskPages>(keys.tasks, (old) =>
    old && {
      ...old,
      pages: old.pages.map((page) => ({ ...page, tasks: page.tasks.filter((t) => t.id !== id) })),
    },
  );
  qc.setQueryData(keys.task(id), null);
  qc.setQueryData<Task[]>(keys.chats, (old) => old?.filter((t) => t.id !== id));
  qc.setQueryData<Task[]>(keys.boardSubtasks, (old) => old?.filter((t) => t.id !== id));
  for (const [key, data] of qc.getQueriesData<Task[]>({ queryKey: ["source-tasks"] })) {
    if (data?.some((t) => t.id === id)) qc.setQueryData(key, data.filter((t) => t.id !== id));
  }
  for (const [key, data] of qc.getQueriesData<Task[]>({ queryKey: ["project-conversations"] })) {
    if (data?.some((t) => t.id === id)) qc.setQueryData(key, data.filter((t) => t.id !== id));
  }
  for (const [key, data] of qc.getQueriesData<Task[]>({ queryKey: ["project-chats"] })) {
    if (data?.some((t) => t.id === id)) qc.setQueryData(key, data.filter((t) => t.id !== id));
  }
  for (const [key, data] of qc.getQueriesData<TaskPages>({ queryKey: ["board"] })) {
    if (data) qc.setQueryData(key, withoutTask(data, id));
  }
  void qc.invalidateQueries({ queryKey: ["board-counts"] });
  qc.removeQueries({ queryKey: keys.activity(id) });
  qc.removeQueries({ queryKey: keys.events(id) });
  qc.removeQueries({ queryKey: keys.review(id) });
  void qc.invalidateQueries({ queryKey: ["tree"] });
  void qc.invalidateQueries({ queryKey: keys.counts });
}

function withoutTask(data: TaskPages, id: string): TaskPages {
  return { ...data, pages: data.pages.map((page) => ({ ...page, tasks: page.tasks.filter((t) => t.id !== id) })) };
}

/**
 * Leva a tarefa atualizada às colunas do quadro em cache: troca no lugar se ela continua na
 * mesma coluna, tira de onde não cabe mais e recarrega a coluna em que ela deve aparecer.
 */
function syncBoard(qc: QueryClient, task: Task, moved: boolean) {
  const projects = qc.getQueryData<Project[]>(keys.projects) ?? [];
  const target = columnOf(task);
  for (const query of qc.getQueryCache().findAll({ queryKey: ["board"] })) {
    const data = query.state.data as TaskPages | undefined;
    if (!data) continue;
    const [, filter, column] = query.queryKey as ReturnType<typeof keys.board>;
    const fits = column === target && matchesBoard(task, filter, projects);
    const has = data.pages.some((page) => page.tasks.some((t) => t.id === task.id));
    if (has && fits) {
      qc.setQueryData<TaskPages>(query.queryKey, {
        ...data,
        pages: data.pages.map((page) => ({ ...page, tasks: page.tasks.map((t) => (t.id === task.id ? task : t)) })),
      });
    } else if (has) {
      qc.setQueryData(query.queryKey, withoutTask(data, task.id));
    } else if (fits) {
      void qc.invalidateQueries({ queryKey: query.queryKey, exact: true });
    }
  }
  if (moved) void qc.invalidateQueries({ queryKey: ["board-counts"] });
}

/** Guarda a resposta parcial, se ela ainda não foi substituída por um evento gravado. */
function setPartial(qc: QueryClient, partial: TaskPartial) {
  const events = qc.getQueryData<TaskEvent[]>(keys.events(partial.task_id));
  if (events && (events.at(-1)?.seq ?? 0) > partial.seq) return;
  qc.setQueryData(keys.partial(partial.task_id), partial);
}

function clearPartial(qc: QueryClient, id: string, seq = Number.POSITIVE_INFINITY) {
  const current = qc.getQueryData<TaskPartial | null>(keys.partial(id));
  if (current && current.seq < seq) qc.setQueryData(keys.partial(id), null);
}

/** A resposta que o agent está escrevendo agora, ou `null`. */
export function useTaskPartial(id: string) {
  return useQuery<TaskPartial | null>({
    queryKey: keys.partial(id),
    queryFn: () => null,
    enabled: false,
    initialData: null,
    staleTime: Number.POSITIVE_INFINITY,
  }).data;
}

type RecoverConversation = (id: string, through?: number) => void;

function appendEvent(qc: QueryClient, event: TaskEvent, recover: RecoverConversation) {
  // A parcial sai e o evento entra numa notificação só: a resposta ao vivo vira o texto gravado no mesmo
  // render, sem um quadro vazio no meio (que recriaria o texto e o animaria de novo).
  notifyManager.batch(() => {
    clearPartial(qc, event.task_id, event.seq);
    const recent = qc.getQueryData<TaskEvent[]>(keys.activity(event.task_id));
    if (recent && event.seq > (recent.at(-1)?.seq ?? 0)) {
      qc.setQueryData(keys.activity(event.task_id), [...recent, event].slice(-ACTIVITY_TAIL));
    }
    const key = keys.events(event.task_id);
    const old = qc.getQueryData<TaskEvent[]>(key);
    const last = old?.at(-1)?.seq ?? 0;
    if (event.seq <= last) return;
    if (old && event.seq === last + 1) qc.setQueryData(key, [...old, event]);
    else recover(event.task_id, event.seq);
  });
}

async function refreshCodexEdits(qc: QueryClient, id: string) {
  const key = keys.events(id);
  const events = qc.getQueryData<TaskEvent[]>(key);
  if (!events) return;
  const start = events.findLastIndex((event) => event.type === "user_message" || event.type === "delivery");
  const after = start > 0 ? events[start - 1]?.seq : undefined;
  if (!events.slice(Math.max(0, start)).some((event) =>
    event.type === "tool_call" && event.name === "file_change"
    && codexFileChanges(event.input).some((file) => file.added == null || file.removed == null),
  )) return;
  const fetched = await api.events(id, after);
  const counts = new Map(fetched.flatMap((event) =>
    event.type === "tool_call" && event.name === "file_change"
    && codexFileChanges(event.input).some((file) => file.added != null && file.removed != null)
      ? [[event.seq, event] as const] : [],
  ));
  if (counts.size) qc.setQueryData<TaskEvent[]>(key, (current) =>
    current?.map((event) => counts.get(event.seq) ?? event),
  );
}

function invalidateBusQueries(qc: QueryClient) {
  void qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "events" });
}

function resync(qc: QueryClient, seqs: Record<string, number>, recover: RecoverConversation) {
  invalidateBusQueries(qc);
  for (const [key, events] of qc.getQueriesData<TaskEvent[]>({ queryKey: ["events"] })) {
    const id = key[1] as string;
    // O daemon só informa as ativas. Uma conversa ausente pode ter terminado durante o atraso.
    if (events || id in seqs || qc.getQueryState(key)?.fetchStatus === "fetching") recover(id, seqs[id]);
  }
}

function contiguous(events: TaskEvent[], last: number) {
  return events.every((event, index) => event.seq === last + index + 1);
}

/** Uma recuperação por conversa, com o maior seq anunciado enquanto o REST está em voo. */
function conversationRecovery(qc: QueryClient, disposed: () => boolean): RecoverConversation {
  const pending = new WeakMap<object, { through: number; refresh: boolean }>();
  return (id, through) => {
    const key = keys.events(id);
    const query = qc.getQueryCache().find({ queryKey: key });
    if (!query || disposed()) return;
    const cached = () => qc.getQueryData<TaskEvent[]>(key);
    const current = () => !disposed() && qc.getQueryCache().find({ queryKey: key }) === query;
    const latest = () => cached()?.at(-1)?.seq ?? 0;
    if (through !== undefined && cached() && through <= latest()) return;
    const active = pending.get(query);
    if (active) {
      active.through = Math.max(active.through, through ?? 0);
      active.refresh ||= through === undefined;
      return;
    }
    const recovery = { through: through ?? 0, refresh: through === undefined };
    pending.set(query, recovery);

    const publish = (events: TaskEvent[]) => notifyManager.batch(() => {
      clearPartial(qc, id, events.at(-1)?.seq ?? 0);
      qc.setQueryData(key, events);
    });

    const run = async () => {
      try {
        // Compartilha a primeira leitura com o componente. Depois dela, o cache já tem um cursor.
        if (!cached()) await qc.ensureQueryData(eventsQuery(id));
        while (current() && (recovery.refresh || recovery.through > latest())) {
          const target = recovery.through;
          const after = latest();
          recovery.refresh = false;
          const missing = await api.events(id, after).catch(() => undefined);
          if (!current()) return;
          const have = cached() ?? [];
          const last = have.at(-1)?.seq ?? 0;
          const fresh = missing?.filter((event) => event.seq > last);
          if (fresh && contiguous(fresh, last) && (fresh.at(-1)?.seq ?? last) >= target) {
            if (fresh.length) publish([...have, ...fresh]);
            continue;
          }

          // Se o delta falhar ou vier incompleto, relê a conversa. O WS pode ter avançado enquanto isso.
          const full = await api.events(id);
          if (!current()) return;
          const fullLast = full.at(-1)?.seq ?? 0;
          if (!contiguous(full, 0) || Math.max(fullLast, latest()) < target) throw new Error("Eventos incompletos");
          publish([...full, ...(cached() ?? []).filter((event) => event.seq > fullLast)]);
        }
      } catch {
        // Mantém o prefixo válido e permite nova tentativa ao montar ou receber outro aviso.
        if (current()) void qc.invalidateQueries({ queryKey: key, refetchType: "none" });
      } finally {
        pending.delete(query);
      }
    };
    void run();
  };
}

/**
 * Tarefas cujos eventos este cliente usa: as que têm a conversa (`events`) ou a atividade recente
 * (`activity`) no cache do Query, com tela aberta ou não (o cache precisa continuar em dia até ser
 * descartado). O daemon só manda os `task_event` delas.
 */
function watchedTasks(qc: QueryClient): string[] {
  const ids = new Set<string>();
  for (const query of qc.getQueryCache().getAll()) {
    const [kind, id] = query.queryKey;
    if ((kind === "events" || kind === "activity") && typeof id === "string") ids.add(id);
  }
  return [...ids].sort();
}

export type Connection = "connecting" | "online" | "offline";

export function useDaemonSync(): Connection {
  const qc = useQueryClient();
  const [connection, setConnection] = useState<Connection>("connecting");
  useJobTransitions();

  useEffect(() => {
    let ws: WebSocket | null = null;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let attempt = 0;
    let disposed = false;
    const recover = conversationRecovery(qc, () => disposed);
    // A última lista enviada nesta conexão; `null` força o envio (conexão nova).
    let watched: string | null = null;

    const watch = () => {
      // 1 = OPEN (o número, para valer também com o WebSocket trocado nos testes).
      if (ws?.readyState !== 1) return;
      const tasks = watchedTasks(qc);
      const next = tasks.join(",");
      if (next === watched) return;
      watched = next;
      ws.send(JSON.stringify({ kind: "watch", tasks }));
    };
    // Uma conversa entrou no cache ou saiu dele: a lista muda.
    const unwatch = qc.getQueryCache().subscribe((event) => {
      if (event.type === "added" || event.type === "removed") watch();
    });

    const connect = () => {
      ws = new WebSocket(api.wsUrl(), api.wsProtocols());
      ws.onopen = () => {
        attempt = 0;
        watched = null;
        watch();
        setConnection("online");
        invalidateBusQueries(qc);
      };
      ws.onmessage = (msg) => {
        const bus = JSON.parse(msg.data) as BusMessage;
        if (bus.kind === "task_updated") {
          const before = qc.getQueryData<Task | null>(keys.task(bus.data.id)) ?? cachedTask(qc, bus.data.id);
          upsertTask(qc, bus.data);
          if (isIdle(bus.data.status)) {
            clearPartial(qc, bus.data.id);
            if (before && !isIdle(before.status) && bus.data.agent === "codex") {
              void refreshCodexEdits(qc, bus.data.id).catch(() => {});
            }
          }
          // Só avisa a transição que este cliente viu acontecer, não o que já estava parado.
          if (before && !isSettled(before.status)) notifyTaskFinished(bus.data);
          if (before) notifyCostAlert(bus.data, before);
          // O pedido de permissão que este cliente viu abrir (ADR 0028): o agent está parado esperando o usuário.
          if (before && before.waiting !== "permission" && bus.data.waiting === "permission") notifyApproval(bus.data);
        }
        else if (bus.kind === "task_event") appendEvent(qc, bus.data, recover);
        else if (bus.kind === "task_partial") setPartial(qc, bus.data);
        else if (bus.kind === "task_deleted") removeTask(qc, bus.data);
        // Os avisos aparecem na comunicação das tarefas.
        else if (bus.kind === "task_note") void qc.invalidateQueries({ queryKey: [COMMS_KEY], predicate: (q) => String(q.queryKey[2]).startsWith("task:") });
        else if (bus.kind === "projects_changed") void invalidateProjects(qc);
        else if (bus.kind === "presets_changed") void qc.invalidateQueries({ queryKey: keys.presets });
        else if (bus.kind === "templates_changed") void qc.invalidateQueries({ queryKey: keys.templates });
        else if (bus.kind === "limits_updated") {
          qc.setQueryData<AgentLimits[]>(keys.limits, (list) =>
            list ? upsertLimits(list, bus.data) : list);
        }
        else if (bus.kind === "sessions_changed") invalidateSessions(qc, bus.data);
        else if (bus.kind === "services_changed") void qc.invalidateQueries({ queryKey: SERVICES_KEY });
        else if (bus.kind === "service_suggestions_changed") void invalidateServiceSuggestions(qc, bus.data.project_id);
        else if (bus.kind === "plugins_changed") void qc.invalidateQueries({ queryKey: PLUGINS_KEY, exact: true });
        else if (bus.kind === "journal_changed") void qc.invalidateQueries({ queryKey: JOURNAL_KEY });
        else if (bus.kind === "job_changed") upsertJob(qc, bus.data);
        else if (bus.kind === "work_watch_changed") {
          applyWorkWatch(qc, bus.data.changes);
          notifyWorkItemChanges(bus.data.changes, (change) => changeText(change, i18next.t));
        }
        else if (bus.kind === "resync" && bus.data) resync(qc, bus.data.seqs, recover);
        // Até onde o log foi gravado antes de o daemon passar a enviar os eventos deste cliente.
        else if (bus.kind === "watching") {
          for (const [id, seq] of Object.entries(bus.data.seqs)) recover(id, seq);
        }
        else invalidateBusQueries(qc);
      };
      ws.onclose = () => {
        if (disposed) return;
        setConnection("offline");
        retry = setTimeout(connect, Math.min(1000 * 2 ** attempt++, 10_000));
      };
    };
    connect();
    return () => {
      disposed = true;
      unwatch();
      clearTimeout(retry);
      ws?.close();
    };
  }, [qc]);

  return connection;
}

// A resposta de criar uma tarefa pode chegar depois de o WebSocket já ter trazido estados mais novos dela.
function addTask(qc: QueryClient, task: Task) {
  // Chats não ficam na lista paginada: o estado mais novo deles está em `keys.task` ou na lista de conversas.
  const known = qc.getQueryData<Task | null>(keys.task(task.id))
    ?? cachedTask(qc, task.id)
    ?? qc.getQueryData<Task[]>(keys.chats)?.find((t) => t.id === task.id);
  if (!known) upsertTask(qc, task);
}

/** Último evento das tarefas rodando; relido a cada 30 s enquanto houver alguma. */
export function useRunningActivity(enabled: boolean) {
  return useQuery({
    queryKey: ["task-activity"],
    queryFn: () => api.activity(),
    enabled,
    refetchInterval: 30_000,
    staleTime: 15_000,
  });
}

export function useFavoritePrompts() {
  return useQuery({ queryKey: keys.favorites, queryFn: () => api.favoritePrompts() });
}

/** Troca a lista inteira de prompts favoritos (o daemon normaliza e devolve). */
export function useSetFavoritePrompts() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (list: string[]) => api.setFavoritePrompts(list),
    onSuccess: (list) => qc.setQueryData(keys.favorites, list),
  });
}

/** Tarefas e custo por preset nos últimos `days` dias. */
export function usePresetUsage(days: number, enabled = true) {
  return useQuery({ queryKey: ["preset-usage", days], queryFn: () => api.presetUsage(days), enabled, staleTime: 60_000 });
}

export function usePresets() {
  return useQuery({ queryKey: keys.presets, queryFn: () => api.presets() });
}

/** Cria (sem `id`) ou atualiza um preset. */
export function useSavePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: PresetInput }) =>
      id ? api.updatePreset(id, input) : api.createPreset(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.presets }),
  });
}

export function useDeletePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deletePreset(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.presets }),
  });
}

/** Cria uma cópia do preset no daemon ("<nome> (cópia)") e a põe no cache. */
export function useDuplicatePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.duplicatePreset(id),
    onSuccess: (copy) => {
      qc.setQueryData(keys.presets, (list: (typeof copy)[] | undefined) => (list ? [...list, copy] : list));
      void qc.invalidateQueries({ queryKey: keys.presets });
    },
  });
}

/** Versão da CLI (`--version`); só consulta quando `enabled`, porque abre o processo. */
export function useAgentVersion(kind: AgentKind, enabled: boolean) {
  return useQuery({
    queryKey: ["agent-version", kind],
    queryFn: () => api.agentVersion(kind),
    enabled,
    staleTime: 10 * 60_000,
    retry: false,
  });
}

/**
 * Login da CLI pelo comando de status dela (`GET /api/agents/{kind}/login`). Abre processos: só consulta
 * quando `enabled` (os passos do assistente) e fica no cache; outro passo que pergunta de novo usa a mesma
 * resposta. "Conferir de novo" (passo Agents) busca de novo com `staleTime: 0`.
 */
export const agentLoginQuery = (kind: AgentKind) =>
  queryOptions({ queryKey: ["agent-login", kind], queryFn: () => api.agentLogin(kind), retry: false, staleTime: 5 * 60_000 });

export function useAgentLogin(kind: AgentKind, enabled: boolean) {
  return useQuery({ ...agentLoginQuery(kind), enabled });
}

/**
 * O login de várias CLIs de uma vez, pelo mesmo cache de `useAgentLogin` (passe só as que têm a CLI).
 * `settled`: todas responderam, com login conferido ou com erro.
 */
export function useAgentLogins(kinds: readonly AgentKind[]): { logins: Partial<Record<AgentKind, AgentLogin>>; settled: boolean } {
  const results = useQueries({ queries: kinds.map((kind) => agentLoginQuery(kind)) });
  return {
    logins: Object.fromEntries(kinds.flatMap((kind, i) => (results[i]?.data ? [[kind, results[i].data]] : []))),
    settled: results.every((result) => !result.isPending),
  };
}

/** Pastas com sessões das CLIs que ainda não são projetos; só quando `enabled` (o passo Projeto do assistente). */
export function useSessionFolders(enabled: boolean) {
  return useQuery({ queryKey: keys.sessionFolders, queryFn: api.sessionFolders, enabled, retry: false });
}

/** Índice de arquivos do projeto para o `@arquivo` do prompt; só carrega quando `enabled`. */
export function useProjectFileIndex(projectId: string | undefined, enabled: boolean) {
  return useQuery({
    queryKey: ["file-index", projectId ?? ""],
    queryFn: () => api.projectFileIndex(projectId!),
    enabled: enabled && !!projectId,
    staleTime: 30_000,
  });
}

export function useTemplates() {
  return useQuery({ queryKey: keys.templates, queryFn: () => api.templates() });
}

/** Cria (sem `id`) ou atualiza um modelo de tarefa. */
export function useSaveTemplate() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: TemplateInput }) =>
      id ? api.updateTemplate(id, input) : api.createTemplate(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.templates }),
  });
}

export function useDeleteTemplate() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteTemplate(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.templates }),
  });
}

/** Cria uma cópia do modelo no daemon ("<nome> (cópia)") e a põe no cache. */
export function useDuplicateTemplate() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.duplicateTemplate(id),
    onSuccess: (copy) => {
      qc.setQueryData(keys.templates, (list: (typeof copy)[] | undefined) => (list ? [...list, copy] : list));
      void qc.invalidateQueries({ queryKey: keys.templates });
    },
  });
}

export function useRunTemplate() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, projectId, vars }: { id: string; projectId?: string | null; vars?: Record<string, string> }) =>
      api.runTemplate(id, projectId, vars),
    onSuccess: (task) => addTask(qc, task),
  });
}

export function useContinueSession() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ agent, sessionId, prompt, autonomy, chat }: { agent: AgentKind; sessionId: string; prompt: string; autonomy: Autonomy; chat: boolean }) =>
      api.continueSession(agent, sessionId, { prompt, autonomy, chat }),
    onSuccess: (task) => addTask(qc, task),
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
export function useChats(enabled = true) {
  return useQuery({ queryKey: keys.chats, queryFn: () => api.tasks(30, undefined, { ...USER_CHATS }), enabled });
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
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useUnqueueMessage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, item }: { id: string; item: string }) => api.unqueueMessage(id, item),
    onSuccess: (task) => upsertTask(qc, task),
  });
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
  return useMutation({
    mutationFn: ({ id, requestId, answer }: { id: string; requestId: string; answer: PermissionAnswer }) =>
      api.answerPermission(id, requestId, answer),
  });
}

/**
 * Os limites da sessão viva do Claude Code (`limits` de `GET /api/system`): o teto de processos (0: desligada) e o
 * prazo de um pedido de permissão. Lidos uma vez; `undefined` enquanto não chegam ou num daemon antigo.
 */
export function useLiveLimits(enabled = true) {
  const { data } = useQuery({ queryKey: ["system"], queryFn: () => api.system(), retry: false, staleTime: Infinity, enabled });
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

export function useCancelTask() {
  return useMutation({ mutationFn: (id: string) => api.cancel(id) });
}

// A worktree muda por fora do daemon (o agent, um terminal): relê sempre que a revisão abre.
export function useTaskReview(id: string, enabled: boolean, staleTime = 0, refetchInterval?: number | false) {
  return useQuery({
    queryKey: keys.review(id),
    queryFn: () => api.taskReview(id),
    enabled,
    staleTime,
    refetchInterval,
    retry: false,
  });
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
export function useWorktreeChecks() {
  return useQuery({ queryKey: keys.worktreeChecks, queryFn: api.worktreeChecks, staleTime: 0, refetchInterval: 30_000 });
}

export function useMergeWorktree() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.mergeWorktree(id),
    onSuccess: (task) => upsertTask(qc, task),
  });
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
    },
  });
}

function invalidateProjects(qc: QueryClient) {
  void qc.cancelQueries({ queryKey: keys.githubStatus }).then(() => qc.invalidateQueries({ queryKey: keys.githubStatus }));
  // A pasta que virou projeto sai das sugestões do assistente.
  void qc.invalidateQueries({ queryKey: keys.sessionFolders });
  return qc.invalidateQueries({ queryKey: keys.projects });
}

/** Subpastas de uma pasta do host para o navegador de **Adicionar projeto**; só lê enquanto o seletor está aberto. */
export function useDirectoryListing(path: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.directories(path),
    queryFn: () => api.browseDirectories(path || undefined),
    enabled,
    staleTime: 30_000,
    retry: false,
  });
}

export function useAddProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (path: string) => api.addProject(path),
    onSuccess: () => invalidateProjects(qc),
  });
}

export function useUpdateProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: { id: string; name?: string; instructions?: string; defaults?: ProjectDefaults; connections?: string[]; skills?: string[]; local_summaries?: boolean }) =>
      api.updateProject(id, body),
    onSuccess: () => invalidateProjects(qc),
  });
}

export function useRemoveProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.removeProject(id),
    onSuccess: () => invalidateProjects(qc),
  });
}

export { upsertTask };

/** Contas do Claude Code em uso (pastas de configuração), guardadas no daemon. */
export function useClaudeAccounts(enabled = true) {
  return useQuery({ queryKey: ["claude-accounts"], queryFn: () => api.claudeAccounts(), enabled });
}

/** Troca as contas: a lista de agents (Delegar), os limites, as sessões e o uso mudam junto. */
export function useSetClaudeAccounts() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (setting: ClaudeAccountsSetting) => api.setClaudeAccounts(setting),
    onSuccess: (accounts) => {
      qc.setQueryData(["claude-accounts"], accounts);
      // As sessões da conta que saiu somem do índice já; as da conta nova chegam pela releitura.
      for (const key of ["agents", "limits", "system", "usage", "hour-activity", "tool-usage", "session-stats", "session-stat", "local-sessions", "active-sessions", "comms"]) {
        void qc.invalidateQueries({ queryKey: [key] });
      }
    },
  });
}

/** Liga ou desliga o repasse dos limites do plano pelo statusline de uma conta do Claude Code. */
export function useSetClaudeStatusline() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ account, on }: { account: string; on: boolean }) => api.setClaudeStatusline(account, on),
    onSuccess: (accounts) => qc.setQueryData(["claude-accounts"], accounts),
  });
}

/** Escolhe o prazo do cache de prompt de uma conta do Claude Code (`null`: o padrão do Claude Code). */
export function useSetClaudeCacheTtl() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ account, ttl }: { account: string; ttl: CacheTtl | null }) => api.setClaudeCacheTtl(account, ttl),
    onSuccess: (accounts) => qc.setQueryData(["claude-accounts"], accounts),
  });
}

/** O teto da delegação pelos terminais em cada projeto. */
export function useTerminalDelegation() {
  return useQuery({ queryKey: ["terminal-delegation"], queryFn: () => api.terminalDelegation() });
}

export function useSetTerminalDelegation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ project, autonomy }: { project: string; autonomy: Autonomy | null }) => api.setTerminalDelegation(project, autonomy),
    onSuccess: (all) => qc.setQueryData(["terminal-delegation"], all),
  });
}

/** Regras de etiqueta automática, guardadas no daemon. */
export function useLabelRules() {
  return useQuery({ queryKey: ["label-rules"], queryFn: () => api.labelRules() });
}

/** Troca a lista inteira de regras (o daemon valida e devolve normalizada). */
export function useSetLabelRules() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (rules: LabelRule[]) => api.setLabelRules(rules),
    onSuccess: (rules) => qc.setQueryData(["label-rules"], rules),
  });
}

// Bot de documentação (ADR 0033). O daemon não avisa as mudanças do bot pelo barramento: as mutações releem
// as chaves do bot, o fim do job `docbot_analysis` também (`lib/jobs.ts`), o pedido com análise rodando é
// relido de pouco em pouco (para cobrir o job que terminou com esta tela fechada) e as telas do bot, enquanto
// abertas, releem a cada `BOT_POLL_MS` o que a vigia do daemon muda sozinha (merge, release, edição pronta).
const ANALYSIS_POLL_MS = 3_000;
export const BOT_POLL_MS = 30_000;
const EVENTS_LIMIT = 100;

export function useBots(enabled = true) {
  return useQuery({ queryKey: keys.bots, queryFn: () => api.bots(), enabled, retry: false });
}

export function useBot(id: string) {
  return useQuery({ queryKey: keys.bot(id), queryFn: () => api.bot(id), retry: false });
}

export function useBotRequests(botId: string, enabled = true) {
  return useQuery({ queryKey: keys.botRequests(botId), queryFn: () => api.botRequests(botId), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

export function useBotRequest(id: string | null) {
  return useQuery({
    queryKey: keys.botRequest(id ?? ""),
    queryFn: () => api.botRequest(id ?? ""),
    enabled: id !== null,
    retry: false,
    placeholderData: (previous) => (previous?.request.id === id ? previous : undefined),
    refetchInterval: (query) => (query.state.data?.analyses.some((a) => a.status === "running") ? ANALYSIS_POLL_MS : BOT_POLL_MS),
  });
}

export function useBotPending(botId: string, enabled = true) {
  return useQuery({ queryKey: keys.botPending(botId), queryFn: () => api.botPending(botId), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

export function useBotEvents(botId: string, request: string | null, enabled = true) {
  return useQuery({
    queryKey: keys.botEvents(botId, request),
    queryFn: () => api.botEvents(botId, { request: request ?? undefined, limit: EVENTS_LIMIT }),
    enabled,
    retry: false,
    refetchInterval: BOT_POLL_MS,
  });
}

/** Cria (sem `id`) ou muda um bot. */
export function useSaveBot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: BotInput }) => (id ? api.updateBot(id, input) : api.createBot(input)),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

export function useDeleteBot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteBot(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

/** Abre o pedido de um PR e começa a análise; o job entra no cache dos jobs (Atividade). */
export function useAnalyzeDocPull() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ botId, url, force }: { botId: string; url: string; force?: boolean }) => api.analyzeDocPull(botId, { url, force }),
    onSuccess: ({ job }) => {
      if (job) trackStartedJob(qc, job);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

export function useAnalyzeBotRequest() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, force }: { id: string; force?: boolean }) => api.analyzeBotRequest(id, force),
    onSuccess: ({ job }) => {
      if (job) trackStartedJob(qc, job);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

/** Relê o PR, os PRs publicados e as tarefas de edição agora, sem esperar a vigia do daemon. */
export function useRefreshBotRequest() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.refreshBotRequest(id),
    onSuccess: (detail: RequestDetail) => {
      qc.setQueryData(keys.botRequest(detail.request.id), detail);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

export function useMarkBotRequestReleased() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.markBotRequestReleased(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

export type GapAction =
  | { kind: "prepare"; id: string }
  | { kind: "ignore"; id: string; reason: string }
  | { kind: "feedback"; id: string; useful: boolean }
  | { kind: "publish"; id: string; confirm?: boolean };

/**
 * As ações sobre uma lacuna; todas releem o bot (pedido, pendências e histórico), também quando falham: publicar
 * recusado porque a edição mudou já grava a lista nova de arquivos.
 */
export function useGapAction() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (action: GapAction) => {
      switch (action.kind) {
        case "prepare":
          return api.prepareGap(action.id);
        case "ignore":
          return api.ignoreGap(action.id, action.reason);
        case "feedback":
          return api.gapFeedback(action.id, action.useful);
        case "publish":
          return api.publishGap(action.id, action.confirm ?? false);
      }
    },
    onSettled: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

// Bots genéricos, vínculos e agendamentos (ADR 0034). Também sem aviso pelo barramento: as telas releem a cada
// `BOT_POLL_MS`, e as execuções de um bot ou agendamento, de pouco em pouco enquanto alguma roda.
const RUNS_LIVE_MS = 5_000;

// Só `running` muda sozinho a qualquer momento; `queued`, `waiting` e `blocked` esperam o usuário ou a hora marcada.
const runsInterval = (tasks: Task[] | undefined) => (tasks?.some((task) => task.status === "running") ? RUNS_LIVE_MS : BOT_POLL_MS);

/** O resumo dos bots, com as execuções recentes de cada um; relê de pouco em pouco enquanto algum tem execução em andamento. */
export function useBotSummaries(enabled = true) {
  return useQuery({
    queryKey: keys.botSummaries,
    queryFn: () => api.botSummaries(),
    enabled,
    retry: false,
    refetchInterval: (query) => (query.state.data?.some((summary) => (summary.running ?? 0) > 0) ? RUNS_LIVE_MS : BOT_POLL_MS),
  });
}

export function useBotRuns(botId: string, enabled = true) {
  return useQuery({
    queryKey: keys.botRuns(botId),
    queryFn: () => api.botRuns(botId),
    enabled,
    retry: false,
    refetchInterval: (query) => runsInterval(query.state.data),
  });
}

/** Pede ao bot; a tarefa aberta entra no cache das tarefas pelo barramento, como qualquer outra. */
export function useRunBot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ botId, input }: { botId: string; input: BotRunInput }) => api.runBot(botId, input),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

export function useLinks(enabled = true) {
  return useQuery({ queryKey: keys.links, queryFn: () => api.links(), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

/** Cria (sem `id`) ou muda um vínculo; a mudança vale para todos os bots que o usam. */
export function useSaveLink() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: BotLinkInput }) => (id ? api.updateLink(id, input) : api.createLink(input)),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.links });
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

export function useDeleteLink() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteLink(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.links }),
  });
}

export function useSchedules(enabled = true) {
  return useQuery({ queryKey: keys.schedules, queryFn: () => api.schedules(), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

/** A linha do tempo da Agenda: as execuções marcadas nos próximos `days` dias. Fica sob a chave dos agendamentos,
 * então salvar, ligar ou apagar um agendamento relê também a agenda. */
export function useScheduleAgenda(days: number) {
  return useQuery({ queryKey: keys.scheduleAgenda(days), queryFn: () => api.scheduleAgenda(days), retry: false, refetchInterval: BOT_POLL_MS });
}

/** As execuções de um agendamento, das mais novas; `limit` corta no daemon. */
export function useScheduleRuns(id: string, enabled = true, limit?: number) {
  return useQuery({
    queryKey: keys.scheduleRuns(id, limit ?? null),
    queryFn: () => api.scheduleRuns(id, limit),
    enabled,
    retry: false,
    refetchInterval: (query) => runsInterval(query.state.data),
  });
}

/** As próximas datas da recorrência em edição; `null` (recorrência incompleta) não consulta. */
export function useSchedulePreview(recurrence: Recurrence | null) {
  return useQuery({
    queryKey: keys.schedulePreview(recurrence ?? { every: "interval", minutes: 0 }),
    queryFn: () => api.schedulePreview(recurrence!),
    enabled: recurrence !== null,
    retry: false,
    placeholderData: (previous) => previous,
    staleTime: 60_000,
  });
}

const invalidateSchedules = (qc: ReturnType<typeof useQueryClient>) => {
  void qc.invalidateQueries({ queryKey: keys.schedules });
  // O próximo agendamento aparece no resumo dos bots.
  void qc.invalidateQueries({ queryKey: keys.botSummaries });
};

export function useSaveSchedule() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: ScheduleInput }) =>
      id ? api.updateSchedule(id, input) : api.createSchedule(input),
    onSuccess: () => invalidateSchedules(qc),
  });
}

export function useDeleteSchedule() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteSchedule(id),
    onSuccess: () => invalidateSchedules(qc),
  });
}

export function useRunScheduleNow() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.runScheduleNow(id),
    onSettled: () => {
      invalidateSchedules(qc);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}
