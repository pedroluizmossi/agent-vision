import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createSequenceMatcher, formatKeys } from "@/lib/commands";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const agent = createAgent();

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrigir o login quebrado",
  cwd: "/projetos/meu app",
  role: null,
  model: null,
  autonomy: "edit",
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

function setupDaemon() {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("sequências de teclas: tecla solta, prefixo g e prazo do prefixo", () => {
  const match = createSequenceMatcher(1000);
  expect(match("?", 0)).toBe("shortcuts");
  expect(match("g", 0)).toBeNull();
  expect(match("b", 500)).toBe("board");
  expect(match("g", 1000)).toBeNull();
  expect(match("h", 3000)).toBeNull();
  expect(match("x", 3100)).toBeNull();
  expect(formatKeys(["mod+k"], true)).toEqual(["⌘K"]);
  expect(formatKeys(["mod+k"], false)).toEqual(["Ctrl+K"]);
});

test("paleta de comandos abre as páginas dos projetos e tarefas recentes", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });

  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Paleta de comandos", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  await palette.findByRole("option", { name: /corrigir o login/ });
  fireEvent.click(palette.getByRole("option", { name: /meu app/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1"));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Paleta de comandos" })).toBeNull());

  fireEvent.click(screen.getByRole("button", { name: "Paleta de comandos" }));
  const again = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await again.findByRole("option", { name: /corrigir o login/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${task.id}`));
});

test("atalhos de uma tecla navegam, mostram a ajuda e podem ser desligados", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });

  fireEvent.keyDown(document.body, { key: "g" });
  fireEvent.keyDown(document.body, { key: "b" });
  await waitFor(() => expect(router.state.location.pathname).toBe("/board"));

  fireEvent.keyDown(document.body, { key: "?" });
  const help = within(await screen.findByRole("dialog", { name: "Atalhos de teclado" }));
  expect(help.getByText("Ir para o quadro")).toBeTruthy();
  fireEvent.click(help.getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Atalhos de teclado" })).toBeNull());
});

test("com os atalhos de uma tecla desligados, só a paleta responde", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", keyboardShortcuts: false }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });
  fireEvent.keyDown(document.body, { key: "g" });
  fireEvent.keyDown(document.body, { key: "b" });
  fireEvent.keyDown(document.body, { key: "?" });
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(router.state.location.pathname).toBe("/");
  expect(screen.queryByRole("dialog", { name: "Atalhos de teclado" })).toBeNull();
});
