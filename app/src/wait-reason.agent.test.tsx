import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "esperando vaga", cwd: "/p", role: null, model: null,
  autonomy: "edit", status: "queued", created_at: new Date().toISOString(), started_at: null, finished_at: null, exit_code: null,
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
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 2, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/board"] }))} /></QueryClientProvider>);
  expect((await screen.findAllByText("esperando vaga no projeto")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("esperando a tarefa cccccccc terminar")).length).toBeGreaterThan(0);
});
