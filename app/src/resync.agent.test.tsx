import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type EventKind, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "migre o banco",
  cwd: "/projetos/meu app",
  role: "Migrador",
  model: null,
  autonomy: "read_only",
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

const event = (seq: number, kind: EventKind): TaskEvent =>
  ({ ...kind, task_id: task.id, seq, ts: "2026-11-24T00:00:30Z" }) as TaskEvent;

let socket: FakeSocket;
class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    socket = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

// Sem a animação do texto que chega (`textAnimation`): ela parte a frase em palavras e o teste procura a frase.
afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("depois de perder atualizações, a conversa busca só os eventos que faltam", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const events = vi.spyOn(api, "events").mockImplementation(async (_id, after) =>
    after == null
      ? [event(1, { type: "user_message", text: task.prompt }), event(2, { type: "message", text: "Lendo o esquema." })]
      : [event(3, { type: "message", text: "Criei a migração." }), event(4, { type: "message", text: "Rodei os testes." })],
  );
  vi.stubGlobal("WebSocket", FakeSocket);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, textAnimation: "off" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );

  expect(await screen.findByText("Lendo o esquema.")).toBeTruthy();
  const full = events.mock.calls.filter(([, after]) => after == null).length;

  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "resync", data: { seqs: { [task.id]: 4 } } }) }));

  expect(await screen.findByText("Rodei os testes.")).toBeTruthy();
  expect(screen.getByText("Criei a migração.")).toBeTruthy();
  expect(screen.getByText("Lendo o esquema.")).toBeTruthy();
  expect(events).toHaveBeenCalledWith(task.id, 2);
  // A conversa inteira não foi relida.
  await waitFor(() => expect(events.mock.calls.filter(([, after]) => after == null)).toHaveLength(full));
});

test("a tarefa que terminou durante o atraso também busca o fim da conversa", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const events = vi.spyOn(api, "events").mockImplementation(async (_id, after) =>
    after == null
      ? [event(1, { type: "user_message", text: task.prompt }), event(2, { type: "message", text: "Lendo o esquema." })]
      : [event(3, { type: "message", text: "Migração pronta." })],
  );
  vi.stubGlobal("WebSocket", FakeSocket);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, textAnimation: "off" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );

  expect(await screen.findByText("Lendo o esquema.")).toBeTruthy();
  // Ela já não está entre as ativas: o daemon não manda o seq dela.
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "resync", data: { seqs: {} } }) }));

  expect(await screen.findByText("Migração pronta.")).toBeTruthy();
  expect(events).toHaveBeenCalledWith(task.id, 2);
});
