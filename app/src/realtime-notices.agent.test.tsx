import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import { toast } from "@ui-sdk/react/toast";
import type { ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { useDaemonSync } from "@/lib/daemon";
import { keys } from "@/lib/daemon/cache";
import { taskDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

class Socket {
  static last: Socket;
  readyState = 1;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() { Socket.last = this; }
  send() {}
  close() {}
}

const running = {
  ...taskDefaults, id: "t1", agent: "codex", prompt: "pedido", cwd: "/p", autonomy: "full", status: "running",
  created_at: "2026-12-01T00:00:00Z", started_at: "2026-12-01T00:00:00Z", finished_at: null, exit_code: null,
  session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
} as unknown as Task;
const question = { number: 1, text: "Qual porta?", options: ["8080", "9090"], state: "open" as const, created_at: running.created_at };

async function sync() {
  vi.stubGlobal("WebSocket", Socket);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifications: true, notifyChannel: "app", notifySound: false }));
  const notice = vi.spyOn(toast, "info").mockReturnValue("t" as never);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  client.setQueryData(keys.task(running.id), running);
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  renderHook(() => useDaemonSync(), { wrapper });
  await waitFor(() => expect(Socket.last?.onmessage).toBeTruthy());
  const update = (change: Partial<Task>) =>
    act(() => Socket.last.onmessage!({ data: JSON.stringify({ kind: "task_updated", data: { ...running, ...change } }) }));
  return { notice, update };
}

test("a pergunta de uma tarefa que segue rodando avisa uma vez, e não a cada atualização dela", async () => {
  const { notice, update } = await sync();
  update({ questions: [question] });
  expect(notice).toHaveBeenCalledTimes(1);
  update({ questions: [question], cost_usd: 0.1 });
  update({ questions: [question], cost_usd: 0.2 });
  expect(notice).toHaveBeenCalledTimes(1);
});

test("o turno que termina perguntando ainda avisa, com o texto da pergunta", async () => {
  const { notice, update } = await sync();
  update({ status: "completed", asking: true, summary: "Pergunta: qual banco?" });
  expect(notice).toHaveBeenCalledExactlyOnceWith(expect.any(String), { description: "Qual banco?" });
});
