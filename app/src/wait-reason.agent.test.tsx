import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "esperando vaga", cwd: "/p", role: null, model: null,
  autonomy: "full", status: "queued", created_at: new Date().toISOString(), started_at: null, finished_at: null, exit_code: null,
  session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, waiting: "slot",
};
const chained: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "depois da outra", waiting: "dependency", after: "cccccccc-2222-3333-4444-555555555555" };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("o quadro e a tarefa dizem por que a tarefa está na fila", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([base, chained]);
  vi.spyOn(api, "task").mockResolvedValue(chained);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([chained]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 2 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/board?view=executions"] }))} /></QueryClientProvider>);
  expect((await screen.findAllByText("esperando vaga no projeto")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("esperando a tarefa cccccccc terminar")).length).toBeGreaterThan(0);
});

test("a tarefa rodando diz que espera o segundo plano, sem o botão de começar agora", async () => {
  const background: Task = {
    ...base, id: "dddddddd-2222-3333-4444-555555555555", agent: "claude_code", prompt: "suba o servidor",
    status: "running", started_at: new Date().toISOString(), session_id: "s", waiting: "background",
  };
  vi.spyOn(api, "tasks").mockResolvedValue([background]);
  vi.spyOn(api, "task").mockResolvedValue(background);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([background]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${background.id}`] }))} /></QueryClientProvider>);
  expect((await screen.findAllByText("esperando o que roda em segundo plano")).length).toBeGreaterThan(0);
  expect(screen.queryByRole("button", { name: "Começar agora" })).toBeNull();
});

test("a execução de um item que espera as dependências diz isso, sem o botão que não a adiantaria", async () => {
  const planned: Task = { ...base, id: "eeeeeeee-2222-3333-4444-555555555555", prompt: "integrar o módulo", waiting: "dependency" };
  vi.spyOn(api, "tasks").mockResolvedValue([planned]);
  vi.spyOn(api, "task").mockResolvedValue(planned);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([planned]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${planned.id}`] }))} /></QueryClientProvider>);
  expect((await screen.findAllByText("esperando o aceite das dependências do item")).length).toBeGreaterThan(0);
  expect(screen.queryByRole("button", { name: "Começar agora" })).toBeNull();
});
