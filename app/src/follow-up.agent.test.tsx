import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

const done: Task = {
  id: "aaaaaaaa-1111-2222-3333-444444444444", agent: "claude_code", prompt: "rodar a migração", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "edit", created_at: "2026-11-24T10:00:00Z", started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, retry_of: null,
  status: "completed", summary: "Migração aplicada.",
} as Task;

test("continuar em tarefa nova abre o Delegar com o contexto da anterior", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([done]);
  vi.spyOn(api, "task").mockResolvedValue(done);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${done.id}`] }))} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Mais" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Continuar em tarefa nova" }));
  const dialog = await screen.findByRole("dialog", { name: "Delegar tarefa" });
  const prompt = within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  await waitFor(() => expect(prompt.value).toContain("Pedido anterior:\nrodar a migração"));
  expect(prompt.value).toContain("Resultado:\nMigração aplicada.");
});
