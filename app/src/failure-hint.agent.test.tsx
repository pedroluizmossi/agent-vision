import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

const queued: Task = {
  id: "aaaaaaaa-1111-2222-3333-444444444444", agent: "claude_code", prompt: "rodar a migração", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "edit", created_at: "2026-11-24T10:00:00Z", started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, retry_of: null,
  status: "failed", failure: "rate_limit", summary: "API Error: 429",
} as Task;

test("falha por limite de uso explica e reenvia", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([queued]);
  vi.spyOn(api, "task").mockResolvedValue(queued);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 1, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const retry = vi.spyOn(api, "retry").mockResolvedValue({ ...queued, id: "bbbbbbbb-1111-2222-3333-444444444444", status: "queued", failure: null });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${queued.id}`] }))} /></QueryClientProvider>);
  const hint = await screen.findByRole("status", { name: "Por que a tarefa falhou" });
  expect(hint.textContent).toContain("Limite de uso atingido.");
  fireEvent.click(within(hint).getByRole("button", { name: "Reenviar" }));
  await waitFor(() => expect(retry).toHaveBeenCalledWith(queued.id));
});

test("falha por tempo máximo oferece editar e reenviar", async () => {
  const timedOut = { ...queued, failure: "timeout" } as Task;
  vi.spyOn(api, "tasks").mockResolvedValue([timedOut]);
  vi.spyOn(api, "task").mockResolvedValue(timedOut);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 1, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${timedOut.id}`] }))} /></QueryClientProvider>);
  const hint = await screen.findByRole("status", { name: "Por que a tarefa falhou" });
  expect(hint.textContent).toContain("Tempo máximo atingido.");
  expect(within(hint).getByRole("button", { name: "Editar e reenviar" })).toBeTruthy();
  expect(within(hint).queryByRole("button", { name: "Reenviar" })).toBeNull();
});
