import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";

const task: Task = {
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrigir o login",
  cwd: "/projetos/meu app",
  role: null,
  model: null,
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:01:00Z",
  exit_code: 0,
  session_id: null,
  cost_usd: null,
  summary: "feito",
  retry_of: null,
  turns: 1,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("exportar copia a conversa em Markdown, com ou sem ferramentas", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 1, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const exportTask = vi.spyOn(api, "exportTask").mockResolvedValue("# corrigir o login\n");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Exportar" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar como Markdown" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("# corrigir o login\n"));
  expect(exportTask).toHaveBeenLastCalledWith(task.id, true);

  fireEvent.click(screen.getByRole("button", { name: "Exportar" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar só a conversa (sem ferramentas)" }));
  await waitFor(() => expect(exportTask).toHaveBeenLastCalledWith(task.id, false));

  fireEvent.click(screen.getByRole("button", { name: "Exportar" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar link" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenLastCalledWith(`${location.origin}${location.pathname}#/tasks/${task.id}`),
  );
  expect(exportTask).toHaveBeenCalledTimes(2);
});
