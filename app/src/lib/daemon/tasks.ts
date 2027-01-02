import type { Origin } from "@/lib/origin";
import { QueryClient, infiniteQueryOptions, queryOptions, useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { ApiError, api, type Task } from "@/api";
import { useUserSettings } from "@/lib/settings-context";
import type { UserSettings } from "@/lib/user-settings";
import { WITH_CHATS } from "@/lib/chats";
import { summaryTasks } from "@/lib/daily-summary";
import { columnQuery, toTaskFilter, type BoardFilter, type Column } from "@/lib/board";
import { TASK_PAGE, BOARD_PAGE, ACTIVITY_TAIL, keys, type TaskPage, type TaskPages } from "./cache";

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

// Cada componente que usa a lista refaz o `select` quando ela muda: a primeira conta serve a todos.
const flat = new WeakMap<TaskPages, Task[]>();

function flatten(data: TaskPages): Task[] {
  let tasks = flat.get(data);
  if (!tasks) {
    const seen = new Map<string, Task>();
    for (const page of data.pages) for (const task of page.tasks) seen.set(task.id, task);
    tasks = [...seen.values()].sort((a, b) => b.created_at.localeCompare(a.created_at));
    flat.set(data, tasks);
  }
  return tasks;
}

// O WebSocket já preserva as referências dos eventos anteriores. Evita comparar
// todo o histórico e a janela de atividade a cada evento recebido.
// Fora da tela ele continua em dia pelo WebSocket: guardar por mais tempo evita baixar tudo ao voltar à conversa.
export const eventsQuery = (id: string) =>
  queryOptions({ queryKey: keys.events(id), queryFn: () => api.events(id), structuralSharing: false, gcTime: 30 * 60_000 });

export const dashboardQuery = queryOptions({ queryKey: keys.dashboard, queryFn: () => api.dashboardTasks() });

export function useDashboardTasks() {
  return useQuery(dashboardQuery);
}

export function useTasks(enabled = true, scope?: string) {
  return useInfiniteQuery({
    queryKey: scope ? ["scoped", "tasks", scope] : keys.tasks,
    queryFn: async ({ pageParam }): Promise<TaskPage> => {
      const tasks = scope ? await api.tasks(TASK_PAGE, pageParam, { project: scope }) : await api.tasks(TASK_PAGE, pageParam);
      return { tasks, more: tasks.length === TASK_PAGE };
    },
    initialPageParam: undefined as string | undefined,
    getNextPageParam: tasksQuery.getNextPageParam,
    select: flatten, enabled,
  });
}

/** As tarefas e, com `countChats`, os chats do usuário, na mesma ordem e paginação. */
export function useTasksAndChats(scope?: string) {
  const filter = { ...(useUserSettings().countChats ? WITH_CHATS : {}), ...(scope ? { project: scope } : {}) };
  return useInfiniteQuery({
    queryKey: [...keys.allTasks, filter],
    queryFn: async ({ pageParam }): Promise<TaskPage> => {
      const tasks = await api.tasks(TASK_PAGE, pageParam, filter);
      return { tasks, more: tasks.length === TASK_PAGE };
    },
    initialPageParam: undefined as string | undefined,
    getNextPageParam: tasksQuery.getNextPageParam,
    select: flatten,
  });
}

/** O que os agents fizeram na última semana, para o resumo e as notas de versão; relido a cada abertura. */
export function useSummaryTasks(enabled: boolean) {
  const { countChats } = useUserSettings();
  return useQuery({ queryKey: keys.summaryTasks(countChats), queryFn: () => summaryTasks(countChats), enabled, staleTime: 0 });
}

export function cachedTask(qc: QueryClient, id: string) {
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
 * Contagens do topo e da lateral: só as principais, a menos que `countSubtasks` peça todas, com os chats do usuário
 * enquanto `countChats` valer. Fora do `UserSettingsContext` (o shell do app), quem chama passa as preferências.
 */
export function useTaskCounts(prefs?: Pick<UserSettings, "countSubtasks" | "countChats">, project?: string) {
  const fromContext = useUserSettings();
  const { countSubtasks, countChats: chats } = prefs ?? fromContext;
  const roots = !countSubtasks;
  return useQuery({
    queryKey: [...keys.counts, { roots, chats, project }],
    queryFn: () => api.taskCounts({ ...(roots ? { roots: true } : {}), ...(chats ? WITH_CHATS : {}), ...(project ? { project } : {}) }),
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
  const { countChats } = useUserSettings();
  return useQuery({
    queryKey: [...keys.boardSubtasks, countChats],
    queryFn: () => api.tasks(BOARD_SUBTASKS, undefined, { roots: false, ...(countChats ? WITH_CHATS : {}) }),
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

export function taskActivityQuery(id: string) {
  return queryOptions({
    queryKey: keys.activity(id),
    queryFn: () => api.recentEvents(id, ACTIVITY_TAIL),
    structuralSharing: false,
    retry: false,
  });
}

export function useTaskActivity(id: string, enabled: boolean) {
  return useQuery({ ...taskActivityQuery(id), enabled });
}

/** Busca de texto no daemon; vazia não consulta. Mantém o resultado anterior enquanto digita. */
export function useSearch(q: string, project?: string, origin?: Origin) {
  const text = q.trim();
  return useQuery({
    queryKey: project ? ["scoped", "search", project, text, origin] : ["search", text, origin],
    queryFn: ({ signal }) => api.search(text, 50, signal, project, origin),
    enabled: text.length > 0,
    staleTime: 5_000,
  });
}

export function useTaskEvents(id: string) {
  return useQuery(eventsQuery(id));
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
