import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "refatorar", cwd: "/p", role: null, model: null,
  autonomy: "edit", status: "failed", created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: null,
  session_id: "s1", cost_usd: null, summary: "interrompida: o daemon foi reiniciado", retry_of: null, turns: 1, interrupted: true,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("tarefa interrompida oferece continuar a sessão de onde parou", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 1, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...task, status: "queued", interrupted: false });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Continuar de onde parou" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(task.id, expect.stringContaining("Continue de onde parou")));
});
