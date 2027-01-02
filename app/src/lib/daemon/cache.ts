import { QueryCache, QueryClient, type InfiniteData } from "@tanstack/react-query";
import { ApiError, type IntegrationProvider, type Task, type UsageSource } from "@/api";
import { BOTS_KEY } from "@/lib/bot-links";
import { type BoardFilter, type Column } from "@/lib/board";
import type { Recurrence } from "@/api";
import { LINKS_KEY } from "@/lib/bots";
import { SCHEDULES_KEY } from "@/lib/schedules";
import { type WorkItemFilters } from "./projects";

/** O repositório tem as issues desligadas: o daemon já tirou a fonte do projeto, e a lista é relida. */
export function followDisabledIssues(client: () => QueryClient) {
  return new QueryCache({
    onError: (error) => {
      if (error instanceof ApiError && error.code === "issues_disabled") void client().invalidateQueries({ queryKey: ["integrations"] });
    },
  });
}

export const queryClient: QueryClient = new QueryClient({
  queryCache: followDisabledIssues(() => queryClient),
  defaultOptions: {
    // O WebSocket mantém o cache em dia; refetch só ao reconectar.
    queries: { staleTime: Infinity, refetchOnWindowFocus: false, retry: 1 },
  },
});

export const TASK_PAGE = 50;
/** Cartões por página em cada coluna do quadro. */
export const BOARD_PAGE = 30;
/** Eventos recentes por tarefa no mural: cabe o cartão em foco, que mostra até 80 linhas. */
export const ACTIVITY_TAIL = 200;

export const keys = {
  agents: ["agents"] as const,
  dashboard: ["dashboard-tasks"] as const,
  tasks: ["tasks"] as const,
  /** Tarefas e chats do usuário na mesma lista paginada (a tabela). */
  allTasks: ["scoped", "all-tasks"] as const,
  /** O que o resumo do período lê ao abrir. */
  summaryTasks: (chats: boolean) => ["summary-tasks", chats] as const,
  task: (id: string) => ["task", id] as const,
  counts: ["task-counts"] as const,
  worktreeChecks: ["worktree-checks"] as const,
  /** O que não está bem agora, sem abrir processo (`GET /api/problems`). */
  problems: ["problems"] as const,
  /** A conferência de verdade, que abre as CLIs: ao abrir a tela e ao pedir. */
  problemsCheck: ["problems-check"] as const,
  usage: (days: number, source: UsageSource = "tasks") => ["usage", days, source] as const,
  projects: ["projects"] as const,
  sessionFolders: ["session-folders"] as const,
  repoStatus: ["repo-status"] as const,
  projectCode: (projectId: string) => ["project-code", projectId] as const,
  events: (id: string) => ["events", id] as const,
  /** Resposta sendo gerada (`task_partial`); some quando chega um evento gravado depois dela. */
  partial: (id: string) => ["partial", id] as const,
  /** O contexto por turno que a própria conversa mostra. Fora de `usage-context`, que o fim de qualquer tarefa relê. */
  conversationContext: (id: string) => ["conversation-context", id] as const,
  chats: ["chats"] as const,
  review: (id: string) => ["review", id] as const,
  git: (projectId: string) => ["git", projectId] as const,
  branches: (projectId: string) => ["git", projectId, "branches"] as const,
  directories: (path: string) => ["directories", path] as const,
  changes: (projectId: string) => ["project-changes", projectId] as const,
  board: (filter: BoardFilter, column: Column, pageSize: number) => ["board", filter, column, pageSize] as const,
  boardCounts: (filter: BoardFilter) => ["board-counts", filter] as const,
  activity: (id: string) => ["activity", id] as const,
  providers: ["providers"] as const,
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
  /** O que a conversa espera de fora (ADR 0079). */
  watches: (id: string) => ["watches", id] as const,
  limits: ["limits"] as const,
  /** Subtarefas recentes, para o quadro saber quais cartões têm subtarefas sem carregá-las nas colunas. */
  boardSubtasks: ["board-subtasks"] as const,
  /** Conversas do projeto com o coordenador (`lib/project-conversation.ts`). */
  conversations: (projectId: string) => ["project-conversations", projectId] as const,
  /** Chats do usuário abertos na pasta de um projeto (`lib/chats.ts`). */
  projectChats: (projectId: string) => ["project-chats", projectId] as const,
  /** O que os chats do usuário delegaram, de todos os projetos. */
  chatSubtasks: ["chat-subtasks"] as const,
  /** Bots: tudo debaixo de `BOTS_KEY`, para uma mutação reler o bot inteiro. */
  bots: BOTS_KEY,
  bot: (id: string) => [...BOTS_KEY, id] as const,
  botEvents: (id: string) => [...BOTS_KEY, id, "events"] as const,
  botSummaries: [...BOTS_KEY, "summary"] as const,
  botRuns: (id: string) => [...BOTS_KEY, id, "runs"] as const,
  links: LINKS_KEY,
  schedules: SCHEDULES_KEY,
  scheduleRuns: (id: string, limit: number | null = null) => [...SCHEDULES_KEY, id, "runs", limit] as const,
  schedulePreview: (recurrence: Recurrence) => [...SCHEDULES_KEY, "preview", JSON.stringify(recurrence)] as const,
  scheduleAgenda: (days: number) => [...SCHEDULES_KEY, "agenda", days] as const,
};

/** Do que é de outra máquina (ADR 0126), à parte das locais e com a máquina na chave. */
export const remoteKeys = {
  machines: ["machines"] as const,
  catalogs: ["machine-catalog"] as const,
  catalog: (machine: string) => ["machine-catalog", machine] as const,
  grants: ["machine-grants"] as const,
  tasks: ["remote-tasks"] as const,
  events: (machine: string, id: string) => ["remote-events", machine, id] as const,
  review: (machine: string, id: string) => ["remote-review", machine, id] as const,
};

export type TaskPage = { tasks: Task[]; more: boolean };
export type TaskPages = InfiniteData<TaskPage, string | undefined>;
