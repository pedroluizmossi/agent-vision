import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";

const HINT = /fechar o app para estas tarefas/;

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Simula o app desktop: o shell responde se o daemon é o embutido. */
function desktop(embedded: boolean) {
  const invoke = vi.fn(async (command: string) => {
    if (command === "daemon_embedded") return embedded;
    if (command === "daemon_token") return "token-de-teste";
    return undefined;
  });
  vi.stubGlobal("__TAURI__", { core: { invoke }, event: { listen: async () => () => {} } });
  return invoke;
}

async function openDelegate(settings: Record<string, unknown> = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, ...settings }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  return within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
}

test("com o daemon embutido, o Delegar avisa que fechar o app para as tarefas", async () => {
  const invoke = desktop(true);
  const dialog = await openDelegate();
  expect(await dialog.findByText(HINT)).toBeTruthy();
  expect(dialog.getByText(HINT).textContent).toContain("av daemon");
  expect(invoke).toHaveBeenCalledWith("daemon_embedded");
});

test("com o daemon de fora, o Delegar não mostra a dica", async () => {
  const invoke = desktop(false);
  const dialog = await openDelegate();
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("daemon_embedded"));
  expect(dialog.queryByText(HINT)).toBeNull();
});

test("no navegador, sem o shell do Tauri, o Delegar não mostra a dica", async () => {
  const dialog = await openDelegate();
  expect(dialog.queryByText(HINT)).toBeNull();
});

test("a preferência desligada esconde a dica mesmo com o daemon embutido", async () => {
  const invoke = desktop(true);
  const dialog = await openDelegate({ embeddedDaemonHint: false });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("daemon_embedded"));
  expect(dialog.queryByText(HINT)).toBeNull();
});
