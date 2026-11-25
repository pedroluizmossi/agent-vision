import { chooseMore } from "@/test/task-actions";
import { render, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { ApiError, api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555", agent: "codex", prompt: "corrigir o login", cwd: "/projetos/meu app", role: null,
  model: null, autonomy: "edit", status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null,
  exit_code: 0, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("abrir no editor pede ao daemon e mostra o erro quando o editor não existe", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 1, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const open = vi.spyOn(api, "openTaskInEditor")
    .mockResolvedValueOnce({ opened: "/projetos/meu app" })
    .mockRejectedValueOnce(new ApiError("o editor `code` não está no PATH do daemon (defina AV_EDITOR)", 400));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);

  const success = vi.spyOn(toast, "success");
  const error = vi.spyOn(toast, "error");
  await chooseMore("Abrir no editor");
  await waitFor(() => expect(open).toHaveBeenCalledWith(task.id));
  await waitFor(() => expect(success).toHaveBeenCalledWith("Aberto no editor", { description: "/projetos/meu app" }));
  await chooseMore("Abrir no editor");
  await waitFor(() =>
    expect(error).toHaveBeenCalledWith("Não deu para abrir o editor", { description: expect.stringContaining("não está no PATH") }),
  );
});
