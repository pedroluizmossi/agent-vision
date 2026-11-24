import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const done: Task = {
  id: "aaaaaaaa-1111-2222-3333-444444444444", agent: "claude_code", prompt: "rodar a migração", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "edit", created_at: "2026-11-24T10:00:00Z", started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, retry_of: null,
  status: "running", summary: null,
} as Task;

test("tarefa rodando sem evento além do limite mostra o aviso de parada", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([done]);
  vi.spyOn(api, "task").mockResolvedValue(done);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([{ id: done.id, last_event_at: new Date(Date.now() - 15 * 60_000).toISOString() }]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${done.id}`] }))} /></QueryClientProvider>);
  expect(await screen.findByText("sem atividade há 15 min")).toBeTruthy();
});
