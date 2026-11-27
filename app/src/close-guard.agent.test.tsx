import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { CLOSE_REQUESTED, type CloseRequest } from "@/lib/tauri";

let handler: ((event: { payload: CloseRequest }) => void) | null = null;
const invoke = vi.fn(async (_command: string) => undefined);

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

const counts = (running: number) => ({ queued: 0, running, completed: 0, failed: 0, cancelled: 0, review: 0 });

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
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");

  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");

  handler!({ payload: { embedded: true } });
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Fechar mesmo assim" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});
