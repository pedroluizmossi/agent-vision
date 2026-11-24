import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type AgentInfo, type BusMessage, type Task, type TaskEvent } from "./api";

export type Connection = "connecting" | "online" | "offline";

type Listener = { onEvent: (e: TaskEvent) => void; onResync: () => void };

/** Estado global: tarefas, agents e conexão com o daemon (REST + WebSocket com reconexão). */
export function useOrchestrator() {
  const [tasks, setTasks] = useState<Map<string, Task>>(new Map());
  const [agents, setAgents] = useState<AgentInfo[]>([]);
  const [connection, setConnection] = useState<Connection>("connecting");
  const listeners = useRef(new Set<Listener>());

  const reload = useCallback(async () => {
    const [list, agentList] = await Promise.all([api.tasks(), api.agents()]);
    setTasks(new Map(list.map((t) => [t.id, t])));
    setAgents(agentList);
    listeners.current.forEach((l) => l.onResync());
  }, []);

  useEffect(() => {
    let ws: WebSocket | null = null;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let attempt = 0;
    let disposed = false;

    const connect = () => {
      setConnection((c) => (c === "online" ? "connecting" : c));
      ws = new WebSocket(api.wsUrl());
      ws.onopen = () => {
        attempt = 0;
        setConnection("online");
        reload().catch(() => setConnection("offline"));
      };
      ws.onmessage = (msg) => {
        const bus = JSON.parse(msg.data) as BusMessage;
        if (bus.kind === "task_updated") {
          setTasks((prev) => new Map(prev).set(bus.data.id, bus.data));
        } else if (bus.kind === "task_event") {
          listeners.current.forEach((l) => l.onEvent(bus.data));
        } else {
          reload().catch(() => {});
        }
      };
      ws.onclose = () => {
        if (disposed) return;
        setConnection("offline");
        const delay = Math.min(1000 * 2 ** attempt++, 10_000);
        retry = setTimeout(connect, delay);
      };
    };
    connect();
    return () => {
      disposed = true;
      clearTimeout(retry);
      ws?.close();
    };
  }, [reload]);

  const subscribe = useCallback((l: Listener) => {
    listeners.current.add(l);
    return () => void listeners.current.delete(l);
  }, []);

  const upsert = useCallback((t: Task) => {
    setTasks((prev) => new Map(prev).set(t.id, t));
  }, []);

  const sorted = useMemo(
    () => [...tasks.values()].sort((a, b) => b.created_at.localeCompare(a.created_at)),
    [tasks],
  );

  return { tasks: sorted, byId: tasks, agents, connection, subscribe, upsert };
}

export type Orchestrator = ReturnType<typeof useOrchestrator>;

/** Histórico + eventos ao vivo de uma tarefa. */
export function useTaskEvents(taskId: string | null, subscribe: Orchestrator["subscribe"]) {
  const [events, setEvents] = useState<TaskEvent[]>([]);
  const lastSeq = useRef(0);

  useEffect(() => {
    setEvents([]);
    lastSeq.current = 0;
    if (!taskId) return;
    let active = true;

    const append = (incoming: TaskEvent[]) => {
      const fresh = incoming.filter((e) => e.seq > lastSeq.current);
      if (!fresh.length) return;
      lastSeq.current = fresh[fresh.length - 1].seq;
      setEvents((prev) => [...prev, ...fresh]);
    };
    const catchUp = () =>
      api
        .events(taskId, lastSeq.current || undefined)
        .then((evs) => active && append(evs))
        .catch(() => {});

    // Assina antes de buscar o histórico; `append` descarta duplicados por seq.
    const unsubscribe = subscribe({
      onEvent: (e) => {
        if (e.task_id !== taskId) return;
        // Buraco na sequência (ex.: evento chegou antes do histórico): busca o que falta.
        if (e.seq > lastSeq.current + 1) void catchUp();
        else append([e]);
      },
      onResync: () => void catchUp(),
    });
    void catchUp();
    return () => {
      active = false;
      unsubscribe();
    };
  }, [taskId, subscribe]);

  return events;
}

/** Re-renderiza a cada `ms` para cronômetros ao vivo. */
export function useNow(ms = 1000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

export function usePersistentState<T>(key: string, initial: T) {
  const [value, setValue] = useState<T>(() => {
    try {
      const raw = localStorage.getItem(key);
      return raw ? (JSON.parse(raw) as T) : initial;
    } catch {
      return initial;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(key, JSON.stringify(value));
    } catch {
      /* armazenamento indisponível */
    }
  }, [key, value]);
  return [value, setValue] as const;
}
