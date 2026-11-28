import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { api, type TaskEvent } from "@/api";
import { eventsQuery, useDaemonSync } from "@/lib/daemon";

afterEach(() => vi.unstubAllGlobals());

class Socket {
  static last: Socket;
  readyState = 1;
  sent: { kind: string; tasks: string[] }[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    Socket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send(text: string) {
    this.sent.push(JSON.parse(text));
  }
  close() {}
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
