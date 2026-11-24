import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("manutenção conta antes de apagar tarefas antigas", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "integrationSettings").mockResolvedValue({ github: { enabled: false, assigned_only: false }, azure_devops: null } as never);
  const prune = vi.spyOn(api, "prune")
    .mockResolvedValueOnce({ tasks: 4, subtasks: 2, skipped: 0, dry_run: true })
    .mockResolvedValueOnce({ tasks: 3, subtasks: 2, skipped: 1, dry_run: false });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Manutenção" }));
  fireEvent.click(dialog.getByRole("radio", { name: "90 dias" }));
  fireEvent.click(dialog.getByRole("checkbox", { name: /aguardam revisão/ }));
  fireEvent.click(dialog.getByRole("button", { name: "Contar tarefas antigas" }));
  await waitFor(() => expect(prune).toHaveBeenCalledWith(90, true, true));
  expect((await dialog.findByText(/4 tarefas seriam apagadas, mais 2 subtarefas/)).textContent).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Apagar 4 tarefas" }));
  await waitFor(() => expect(prune).toHaveBeenLastCalledWith(90, true, false));
  expect(await dialog.findByText(/3 tarefas apagadas, mais 2 subtarefas\. 1 pulada porque/)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: /Apagar \d/ })).toBeNull();
});
