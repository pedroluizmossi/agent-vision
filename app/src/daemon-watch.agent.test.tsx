import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskEvent } from "@/api";
import { eventsQuery, keys, useDaemonSync, useTaskPartial, useTaskPartialMode } from "@/lib/daemon";
import { createTranscript, eventsToMessages, updateTranscript } from "@/lib/transcript";
import { taskDefaults } from "@/test/fixtures";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

class Socket {
  static last: Socket;
  readyState = 1;
  sent: { kind: string; tasks: string[] }[] = [];
  /** O que o app disse sobre haver alguém olhando a janela (ADR 0107). */
  looking: boolean[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    Socket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send(text: string) {
    const message = JSON.parse(text);
    if (message.kind === "presence") this.looking.push(message.looking);
    else this.sent.push(message);
  }
  close() {}
  receive(kind: string, data: unknown) {
    this.onmessage?.({ data: JSON.stringify({ kind, data }) });
  }
}

const event = (task_id: string, seq: number) =>
  ({ task_id, seq, ts: "2026-11-24T00:00:00Z", type: "message", text: `linha ${seq}` }) as TaskEvent;

test("o app pede ao daemon só os eventos das conversas em cache e completa o que perdeu", async () => {
  vi.stubGlobal("WebSocket", Socket);
  const fetched = vi.spyOn(api, "events").mockImplementation(async (id, after) =>
    after ? [event(id, 3)] : [event(id, 1), event(id, 2)]);
  const qc = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  renderHook(() => useDaemonSync(), { wrapper });

  // Sem conversa aberta, nenhum evento é pedido.
  await waitFor(() => expect(Socket.last.sent).toEqual([{ kind: "watch", tasks: [] }]));

  await qc.fetchQuery(eventsQuery("b"));
  await qc.fetchQuery(eventsQuery("a"));
  await waitFor(() => expect(Socket.last.sent.at(-1)).toEqual({ kind: "watch", tasks: ["a", "b"] }));

  // O daemon diz até onde o log de `a` já foi: o app busca só o que falta, sem reler a conversa.
  Socket.last.onmessage?.({ data: JSON.stringify({ kind: "watching", data: { seqs: { a: 3, b: 2, c: 9 } } }) });
  await waitFor(() => expect(qc.getQueryData<TaskEvent[]>(["events", "a"])?.map((e) => e.seq)).toEqual([1, 2, 3]));
  expect(fetched).toHaveBeenCalledWith("a", 2);
  // `b` está em dia e `c` não tem conversa em cache: nada é buscado para elas.
  expect(fetched).toHaveBeenCalledTimes(3);

  // A conversa saiu do cache: sai da lista.
  qc.removeQueries({ queryKey: ["events", "b"] });
  await waitFor(() => expect(Socket.last.sent.at(-1)).toEqual({ kind: "watch", tasks: ["a"] }));
});

test("o app diz se alguém olha a janela ao conectar, quando muda e de novo ao reconectar", async () => {
  daemonSync();
  await waitFor(() => expect(Socket.last.looking).toEqual([true]));
  let visibility: DocumentVisibilityState = "hidden";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
  document.dispatchEvent(new Event("visibilitychange"));
  expect(Socket.last.looking).toEqual([true, false]);
  // A conexão nova começa sem saber de nada: escondida, a janela diz que ninguém olha.
  const first = Socket.last;
  first.onclose?.();
  await waitFor(() => expect(Socket.last).not.toBe(first), { timeout: 3_000 });
  await waitFor(() => expect(Socket.last.looking).toEqual([false]));
  visibility = "visible";
  document.dispatchEvent(new Event("visibilitychange"));
  expect(Socket.last.looking).toEqual([false, true]);
});

test("uma consulta sem tarefa ainda não entra na lista das conversas acompanhadas", async () => {
  const { qc } = daemonSync();
  vi.spyOn(api, "events").mockResolvedValue([]);
  // O assistente do item planejado monta a consulta desligada, com o id vazio, antes da primeira pergunta.
  renderHook(() => useQuery({ ...eventsQuery(""), enabled: false }), {
    wrapper: ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>,
  });
  await qc.fetchQuery(eventsQuery("a"));
  await waitFor(() => expect(Socket.last.sent.at(-1)).toEqual({ kind: "watch", tasks: ["a"] }));
});

function daemonSync() {
  vi.stubGlobal("WebSocket", Socket);
  const qc = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  const hook = renderHook(() => useDaemonSync(), { wrapper });
  return { qc, ...hook };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

test("reconecta pelo cursor e mantém a conversa idêntica ao histórico quando REST e WS se cruzam", async () => {
  const id = "a";
  const log = Array.from({ length: 8 }, (_, index) => event(id, index + 1));
  const firstDelta = deferred<TaskEvent[]>();
  const fetched = vi.spyOn(api, "events").mockImplementation(async (_id, after) => {
    if (after === undefined) return log.slice(0, 2);
    if (after === 2) return firstDelta.promise;
    return log.slice(after);
  });
  const { qc } = daemonSync();
  const initial = await qc.fetchQuery(eventsQuery(id));
  const task: Task = {
    ...taskDefaults, id, agent: "codex", prompt: "pedido", cwd: "/projetos/app", autonomy: "read_only",
    status: "running", created_at: log[0].ts, started_at: log[0].ts, finished_at: null, exit_code: null,
    session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
  };
  const transcript = createTranscript();
  updateTranscript(transcript, task, initial);
  await waitFor(() => expect(Socket.last.sent.at(-1)).toEqual({ kind: "watch", tasks: [id] }));

  const before = Socket.last;
  act(() => before.onclose?.());
  await waitFor(() => expect(Socket.last).not.toBe(before), { timeout: 2500 });
  await waitFor(() => expect(Socket.last.sent).toEqual([{ kind: "watch", tasks: [id] }]));

  act(() => {
    Socket.last.receive("watching", { seqs: { [id]: 5 } });
    Socket.last.receive("task_event", log[2]);
    Socket.last.receive("task_event", log[4]);
    Socket.last.receive("task_event", log[7]);
    firstDelta.resolve(log.slice(2, 5));
  });
  await waitFor(() => expect(qc.getQueryData(keys.events(id))).toEqual(log));
  expect(updateTranscript(transcript, task, qc.getQueryData<TaskEvent[]>(keys.events(id))!))
    .toEqual(eventsToMessages(task, log));
  expect(fetched.mock.calls).toEqual([[id], [id, 2], [id, 5]]);
});

test("espera a primeira carga e usa o cursor para um salto recebido durante a leitura", async () => {
  const id = "a";
  const log = [1, 2, 3].map((seq) => event(id, seq));
  const initial = deferred<TaskEvent[]>();
  const fetched = vi.spyOn(api, "events").mockImplementation(async (_id, after) =>
    after === undefined ? initial.promise : log.slice(after));
  const { qc } = daemonSync();
  const first = qc.fetchQuery(eventsQuery(id));
  await waitFor(() => expect(Socket.last.sent.at(-1)).toEqual({ kind: "watch", tasks: [id] }));
  act(() => Socket.last.receive("task_event", log[2]));
  initial.resolve(log.slice(0, 1));
  await first;
  await waitFor(() => expect(qc.getQueryData(keys.events(id))).toEqual(log));
  expect(fetched.mock.calls).toEqual([[id], [id, 1]]);
});

test("refaz a conversa se o delta falhar e conserva o que chegou pelo WS durante a releitura", async () => {
  const id = "a";
  const log = [1, 2, 3, 4].map((seq) => event(id, seq));
  const full = deferred<TaskEvent[]>();
  const fetched = vi.spyOn(api, "events")
    .mockResolvedValueOnce(log.slice(0, 1))
    .mockRejectedValueOnce(new Error("REST indisponível"))
    .mockReturnValueOnce(full.promise);
  const { qc } = daemonSync();
  await qc.fetchQuery(eventsQuery(id));
  await waitFor(() => expect(Socket.last.sent.at(-1)).toEqual({ kind: "watch", tasks: [id] }));
  act(() => Socket.last.receive("task_event", log[2]));
  await waitFor(() => expect(fetched).toHaveBeenCalledTimes(3));
  act(() => {
    for (const next of log.slice(1)) Socket.last.receive("task_event", next);
    full.resolve(log.slice(0, 3));
  });
  await waitFor(() => expect(qc.getQueryData(keys.events(id))).toEqual(log));
  expect(fetched.mock.calls).toEqual([[id], [id, 1], [id]]);
});

test("a tela acompanha só as mudanças de estado enquanto o transcript recebe todo o texto", async () => {
  const qc = new QueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  const renderMode = vi.fn(() => useTaskPartialMode("a"));
  const mode = renderHook(renderMode, { wrapper });
  const text = renderHook(() => useTaskPartial("a"), { wrapper });
  const write = (value: string, thinking: boolean) => {
    qc.setQueryData(keys.partial("a"), { task_id: "a", seq: 1, text: value, thinking });
  };

  write("plano", true);
  await waitFor(() => expect(mode.result.current).toBe("thinking"));
  write("olá", false);
  await waitFor(() => expect(mode.result.current).toBe("writing"));
  renderMode.mockClear();
  write("olá mundo", false);
  await waitFor(() => expect(text.result.current?.text).toBe("olá mundo"));
  expect(renderMode).not.toHaveBeenCalled();
  qc.setQueryData(keys.partial("a"), null);
  await waitFor(() => expect(mode.result.current).toBeNull());
});
