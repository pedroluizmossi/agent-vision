import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const running: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar", cwd: "/projetos/meu app", role: null, model: null,
  autonomy: "full", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: null,
  session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("parar tudo pede confirmação no projeto e na paleta", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const cancelAll = vi.spyOn(api, "cancelAll").mockResolvedValue({ cancelled: 1 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  const button = await screen.findByRole("button", { name: "Parar tudo" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
  const confirm = within(await screen.findByRole("alertdialog", { name: "Parar todas as tarefas de meu app" }));
  expect(cancelAll).not.toHaveBeenCalled();
  fireEvent.click(confirm.getByRole("button", { name: "Parar" }));
  await waitFor(() => expect(cancelAll).toHaveBeenCalledWith("p1"));

  fireEvent.click(screen.getByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await palette.findByRole("option", { name: "Parar todas as tarefas" }));
  const global = within(await screen.findByRole("alertdialog", { name: "Parar todas as tarefas" }));
  fireEvent.click(global.getByRole("button", { name: "Parar" }));
  await waitFor(() => expect(cancelAll).toHaveBeenLastCalledWith(undefined));
});

test("com os chats fora das contagens, parar tudo no projeto ainda alcança o chat rodando", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([{ ...running, chat: true }, { ...running, id: "outro", cwd: "/outra", chat: true }]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", countChats: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  const button = await screen.findByRole("button", { name: "Parar tudo" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
  expect((await screen.findByRole("alertdialog", { name: "Parar todas as tarefas de meu app" })).textContent).toContain("1 tarefa");
});
