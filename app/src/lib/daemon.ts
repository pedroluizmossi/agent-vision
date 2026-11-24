import { useEffect, useState } from "react";
import {
  QueryClient,
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { api, type AgentKind, type BusMessage, type Task, type TaskEvent, type TaskSpec } from "@/api";

export const queryClient = new QueryClient({
  defaultOptions: {
    // O WebSocket mantém o cache em dia; refetch só ao reconectar.
    queries: { staleTime: Infinity, refetchOnWindowFocus: false, retry: 1 },
  },
});

export const keys = {
  agents: ["agents"] as const,
  tasks: ["tasks"] as const,
  events: (id: string) => ["events", id] as const,
};

export const agentsQuery = queryOptions({ queryKey: keys.agents, queryFn: api.agents });

export const tasksQuery = queryOptions({
  queryKey: keys.tasks,
  queryFn: () => api.tasks(),
  select: (tasks: Task[]) =>
    [...tasks].sort((a, b) => b.created_at.localeCompare(a.created_at)),
});

export const eventsQuery = (id: string) =>
  queryOptions({ queryKey: keys.events(id), queryFn: () => api.events(id) });

export function useTasks() {
  return useQuery(tasksQuery);
}

export function useTask(id: string) {
  return useQuery({ ...tasksQuery, select: (tasks) => tasks.find((t) => t.id === id) });
}

export function useTaskEvents(id: string) {
  return useQuery(eventsQuery(id));
}

export function useAgents() {
  return useQuery(agentsQuery);
}

export function useModels(kind: AgentKind, enabled: boolean) {
  return useQuery({
    queryKey: ["models", kind],
    queryFn: ({ signal }) => api.models(kind, signal),
    enabled,
    staleTime: 60_000,
    retry: false,
  });
}

function upsertTask(qc: QueryClient, task: Task) {
  qc.setQueryData<Task[]>(keys.tasks, (old) => {
    if (!old) return old;
    const i = old.findIndex((t) => t.id === task.id);
    if (i === -1) return [task, ...old];
    const next = old.slice();
    next[i] = task;
    return next;
  });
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
        if (bus.kind === "task_updated") upsertTask(qc, bus.data);
        else if (bus.kind === "task_event") appendEvent(qc, bus.data);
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

export function useSubmitTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (spec: TaskSpec) => api.submit(spec),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useRetryTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.retry(id),
    onSuccess: (task) => upsertTask(qc, task),
  });
}

export function useCancelTask() {
  return useMutation({ mutationFn: (id: string) => api.cancel(id) });
}

export { upsertTask };
