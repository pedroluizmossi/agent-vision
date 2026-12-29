import { chooseMore } from "@/test/task-actions";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrigir o login",
  cwd: "/projetos/meu app",
  role: null,
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: 0,
  session_id: null,
  cost_usd: 0.42,
  summary: "Troquei o hash e adicionei teste.",
  retry_of: null,
  turns: 1,
  source: { provider: "github", id: "12", title: "Login quebra", url: "https://github.com/dono/app/issues/12" },
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("comentar na issue abre com o resultado para editar e publica", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const comment = vi.spyOn(api, "commentOnSource")
    .mockRejectedValueOnce(new ApiError("gh: não logado", 502))
    .mockResolvedValue({ ok: true, url: task.source!.url });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);

  await chooseMore("Comentar na issue");
  const dialog = within(await screen.findByRole("dialog", { name: "Comentar na issue" }));
  const field = dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Comentário" });
  expect(field.value.replace(/\u00a0/g, " ")).toBe(
    "Resultado da tarefa do Codex (Concluída) delegada pelo agent-vision:\n\nTroquei o hash e adicionei teste.\n\nCusto: US$ 0,42",
  );
  fireEvent.click(dialog.getByRole("button", { name: "Publicar comentário" }));
  expect((await dialog.findByText(/gh: não logado/)).textContent).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Publicar comentário" }));
  await waitFor(() => expect(comment).toHaveBeenLastCalledWith(task.id, field.value));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Comentar na issue" })).toBeNull());
});

test("tarefa de uma fonte de plugin usa os textos genéricos, sem chave crua", async () => {
  const fromPlugin: Task = {
    ...task,
    source: { provider: "jira", id: "PROJ-12", title: "Tela branca", url: "https://jira.example/browse/PROJ-12" },
  };
  vi.spyOn(api, "tasks").mockResolvedValue([fromPlugin]);
  vi.spyOn(api, "task").mockResolvedValue(fromPlugin);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([fromPlugin]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${fromPlugin.id}`] }))} /></QueryClientProvider>);

  await chooseMore("Comentar no item de origem");
  expect(await screen.findByRole("dialog", { name: "Comentar no item de origem" })).toBeTruthy();
  expect(document.body.textContent).not.toMatch(/sourceComment\.open\.|workItems\.label\./);
});

function renderTask() {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);
}

test("cancelar o comentário e pedir de novo reabre o diálogo", async () => {
  renderTask();
  for (let i = 0; i < 2; i++) {
    await chooseMore("Comentar na issue");
    const dialog = within(await screen.findByRole("dialog", { name: "Comentar na issue" }));
    fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Comentar na issue" })).toBeNull());
  }
});

test("Ctrl+Enter repetido publica um comentário só, e a falha deixa tentar de novo", async () => {
  let fail: (e: Error) => void = () => {};
  const comment = vi.spyOn(api, "commentOnSource")
    .mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }))
    .mockResolvedValue({ ok: true, url: task.source!.url });
  renderTask();
  await chooseMore("Comentar na issue");
  const dialog = within(await screen.findByRole("dialog", { name: "Comentar na issue" }));
  const field = dialog.getByRole("textbox", { name: "Comentário" });
  // As duas teclas no mesmo quadro, antes de o React renderizar, e mais uma depois.
  act(() => {
    fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
    fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  });
  fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  expect(comment).toHaveBeenCalledTimes(1);
  await act(async () => fail(new Error("gh: não logado")));
  expect(await dialog.findByText(/gh: não logado/)).toBeTruthy();
  fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  await waitFor(() => expect(comment).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Comentar na issue" })).toBeNull());
});
