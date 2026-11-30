import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const queued: Task = {
  id: "aaaaaaaa-1111-2222-3333-444444444444", agent: "claude_code", prompt: "rodar a migração", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "edit", status: "queued", created_at: "2026-11-24T10:00:00Z", started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null,
  start_at: "2026-11-24T23:00:00Z", waiting: "schedule",
} as Task;

test("uma tarefa esperando o horário começa agora pelo botão", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([queued]);
  vi.spyOn(api, "task").mockResolvedValue(queued);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const startNow = vi.spyOn(api, "startNow").mockResolvedValue(undefined);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${queued.id}`] }))} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Começar agora" }));
  await waitFor(() => expect(startNow).toHaveBeenCalledWith(queued.id));
});
