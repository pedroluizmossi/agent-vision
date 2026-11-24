import { useEffect, useState } from "react";
import {
  QueryClient,
  infiniteQueryOptions,
  queryOptions,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
  type InfiniteData,
} from "@tanstack/react-query";
import { notifyTaskFinished } from "@/lib/notify";
import { ApiError, api, isTerminal, type AgentKind, type BusMessage, type Task, type TaskEvent, type TaskSpec } from "@/api";

export const queryClient = new QueryClient({
  defaultOptions: {
    // O WebSocket mantém o cache em dia; refetch só ao reconectar.
    queries: { staleTime: Infinity, refetchOnWindowFocus: false, retry: 1 },
  },
});

export const TASK_PAGE = 50;

export const keys = {
  agents: ["agents"] as const,
  tasks: ["tasks"] as const,
  task: (id: string) => ["task", id] as const,
  counts: ["task-counts"] as const,
  projects: ["projects"] as const,
  events: (id: string) => ["events", id] as const,
  review: (id: string) => ["review", id] as const,
  git: (projectId: string) => ["git", projectId] as const,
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

export function useTasks() {
  return useInfiniteQuery({ ...tasksQuery, select: flatten });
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

export function useTaskCounts() {
  return useQuery({ queryKey: keys.counts, queryFn: api.taskCounts });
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

export function useTaskEvents(id: string) {
  return useQuery(eventsQuery(id));
}

export function useAgents() {
  return useQuery(agentsQuery);
}

/** Nome amigável de um modelo, se o catálogo da CLI já estiver em cache (não dispara a consulta). */
export function useModelName(kind: AgentKind, id: string | null | undefined) {
  const { data } = useModels(kind, false);
  return id ? data?.find((m) => m.id === id)?.name : undefined;
}

export function useModels(kind: AgentKind, enabled: boolean) {
  return useQuery({
    queryKey: ["models", kind],
    queryFn: ({ signal }) => api.models(kind, signal),
    enabled,
    // O daemon guarda o catálogo por 10 minutos; aqui basta não repetir a consulta à toa.
    staleTime: 5 * 60_000,
    retry: false,
  });
}

function upsertTask(qc: QueryClient, task: Task) {
  qc.setQueryData<TaskPages>(keys.tasks, (old) => {
    if (!old) return old;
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
  void qc.invalidateQueries({ queryKey: keys.counts });
  // Uma tarefa que terminou provavelmente mexeu nos arquivos.
  if (isTerminal(task.status)) void qc.invalidateQueries({ queryKey: ["git"] });
}

function removeTask(qc: QueryClient, id: string) {
  qc.setQueryData<TaskPages>(keys.tasks, (old) =>
    old && {
      ...old,
      pages: old.pages.map((page) => ({ ...page, tasks: page.tasks.filter((t) => t.id !== id) })),
    },
  );
  qc.setQueryData(keys.task(id), null);
  qc.removeQueries({ queryKey: keys.events(id) });
  qc.removeQueries({ queryKey: keys.review(id) });
  void qc.invalidateQueries({ queryKey: keys.counts });
}

function appendEvent(qc: QueryClient, event: TaskEvent) {
  const key = keys.events(event.task_id);
  const old = qc.getQueryData<TaskEvent[]>(key);
  if (!old) return;
  const last = old.at(-1)?.seq ?? 0;
  if (event.seq <= last) return;
  if (event.seq === last + 1) qc.setQueryData(key, [...old, event]);
  else void qc.invalidateQueries({ queryKey: key });
}

export type Connection = "connecting" | "online" | "offline";

export function useDaemonSync(): Connection {
  const qc = useQueryClient();
  const [connection, setConnection] = useState<Connection>("connecting");

  useEffect(() => {
    let ws: WebSocket | null = null;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let attempt = 0;
    let disposed = false;

    const connect = () => {
      ws = new WebSocket(api.wsUrl());
      ws.onopen = () => {
        attempt = 0;
        setConnection("online");
        void qc.invalidateQueries();
      };
      ws.onmessage = (msg) => {
        const bus = JSON.parse(msg.data) as BusMessage;
        if (bus.kind === "task_updated") {
          const before = qc.getQueryData<Task | null>(keys.task(bus.data.id)) ?? cachedTask(qc, bus.data.id);
          upsertTask(qc, bus.data);
          // Só avisa a transição que este cliente viu acontecer, não o que já estava parado.
          if (before && !isTerminal(before.status)) notifyTaskFinished(bus.data);
        }
        else if (bus.kind === "task_event") appendEvent(qc, bus.data);
        else if (bus.kind === "task_deleted") removeTask(qc, bus.data);
        else if (bus.kind === "projects_changed") void qc.invalidateQueries({ queryKey: keys.projects });
        else void qc.invalidateQueries();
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
      clearTimeout(retry);
      ws?.close();
    };
  }, [qc]);

  return connection;
}

// A resposta de criar uma tarefa pode chegar depois de o WebSocket já ter trazido estados mais novos dela.
function addTask(qc: QueryClient, task: Task) {
  if (!cachedTask(qc, task.id)) upsertTask(qc, task);
}

export function useSubmitTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (spec: TaskSpec) => api.submit(spec),
    onSuccess: (task) => addTask(qc, task),
  });
}

export function useRetryTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.retry(id),
    onSuccess: (task) => addTask(qc, task),
  });
}

export function useCancelTask() {
  return useMutation({ mutationFn: (id: string) => api.cancel(id) });
}

// A worktree muda por fora do daemon (o agent, um terminal): relê sempre que a revisão abre.
export function useTaskReview(id: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.review(id),
    queryFn: () => api.taskReview(id),
    enabled,
    staleTime: 0,
    retry: false,
  });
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
    onSuccess: (_, id) => removeTask(qc, id),
  });
}

export function useAddProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (path: string) => api.addProject(path),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.projects }),
  });
}

export function useRemoveProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.removeProject(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.projects }),
  });
}

export { upsertTask };
