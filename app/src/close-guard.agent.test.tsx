import { taskCountsDefaults } from "@/test/fixtures";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { CLOSE_REQUESTED, type CloseRequest } from "@/lib/tauri";

let handler: ((event: { payload: CloseRequest }) => void) | null = null;
const invoke = vi.fn(async (_command: string): Promise<unknown> => undefined);

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  handler = null;
  invoke.mockClear();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.stubGlobal("__TAURI__", {
    core: { invoke },
    event: {
      listen: async (event: string, fn: (event: { payload: CloseRequest }) => void) => {
        if (event === CLOSE_REQUESTED) handler = fn;
        return () => {};
      },
    },
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const counts = (running: number) => ({ ...taskCountsDefaults, running });

test("fecha direto quando não há nada a perder", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(2));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  // Daemon de fora: as tarefas continuam rodando depois de fechar.
  handler!({ payload: { embedded: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
  expect(invoke).toHaveBeenCalledWith("close_ack");
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("com o daemon embutido e tarefas rodando, pergunta antes de fechar", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(2));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true } });
  const dialog = await screen.findByRole("alertdialog", { name: "Fechar o agent-vision?" });
  expect(within(dialog).getByText(/2 tarefas estão rodando/)).toBeTruthy();
  // Fechar também para os chats, até os da Ajuda.
  expect(api.taskCounts).toHaveBeenCalledWith({ chat: "all" });
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");

  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");

  handler!({ payload: { embedded: true } });
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Fechar mesmo assim" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});

test("com o daemon embutido, conta os serviços com processo", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(0));
  const base = {
    project_id: "p1", command: "pnpm dev", cwd: "", env: {}, created_at: "", updated_at: "", exit_code: null, port: null, started_by: null,
  };
  vi.mocked(api.services).mockResolvedValue([
    { ...base, id: "s1", name: "API", status: "running", pid: 1, started_at: "2026-11-27T10:00:00Z" },
    { ...base, id: "s2", name: "Front", status: "stopping", pid: 2, started_at: "2026-11-27T10:00:00Z" },
    { ...base, id: "s3", name: "Worker", status: "exited", pid: null, started_at: "2026-11-27T10:00:00Z" },
    // `ready` (saúde respondendo) também tem processo.
    { ...base, id: "s4", name: "Pedidos", status: "ready", pid: 4, port: 8080, started_at: "2026-11-27T10:00:00Z" },
  ]);
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true } });
  const dialog = await screen.findByRole("alertdialog", { name: "Fechar o agent-vision?" });
  expect(within(dialog).getByText(/3 serviços estão rodando/)).toBeTruthy();

  // Daemon de fora: os serviços seguem rodando nele.
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  handler!({ payload: { embedded: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});

const withTray = (shown: boolean) => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", closeToTray: true }));
  invoke.mockImplementation(async (command) => (command === "tray_set" || command === "tray_hide" ? shown : undefined));
};

test("com a preferência ligada, fechar esconde na bandeja, mesmo com tarefas rodando", async () => {
  withTray(true);
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(2));
  renderApp();
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("tray_set", { enabled: true, show: "Abrir o agent-vision", quit: "Sair" }));
  handler!({ payload: { embedded: true, quit: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("tray_hide"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");
});

test("sem bandeja no sistema, fechar segue como sempre", async () => {
  withTray(false);
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(0));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true, quit: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});

test("o Sair da bandeja mostra a janela e pergunta quando há tarefas rodando", async () => {
  withTray(true);
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(1));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true, quit: true } });
  expect(await screen.findByRole("alertdialog")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("show_window");
  expect(invoke).not.toHaveBeenCalledWith("tray_hide");
});

test("com a preferência desligada, não há ícone nem bandeja", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(0));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true, quit: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
  expect(invoke.mock.calls.some(([command]) => command.startsWith("tray"))).toBe(false);
});
