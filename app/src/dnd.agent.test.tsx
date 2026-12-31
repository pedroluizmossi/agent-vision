import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { notifyTaskFinished } from "@/lib/notify";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const failed = {
  id: "f1", agent: "codex", prompt: "corrigir o login", cwd: "/p", role: null, model: null, autonomy: "full",
  status: "failed", created_at: "2026-11-24T10:00:00Z", started_at: null, finished_at: null, exit_code: 1,
  session_id: null, cost_usd: null, summary: null, retry_of: null, failure: "network",
} as unknown as Task;

test("não perturbe cala os avisos até ser desligado, e só então aparece no topo", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifications: true, notifyChannel: "app", notifySound: false }));
  const error = vi.spyOn(toast, "error").mockReturnValue("t" as never);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  await screen.findByRole("button", { name: "Configurações" });
  expect(screen.queryByRole("button", { name: /^Não perturbe/ })).toBeNull();
  act(() => runAction("app.dnd.hour"));
  const active = await screen.findByRole("button", { name: /^Não perturbe até / });
  notifyTaskFinished(client, failed);
  expect(error).not.toHaveBeenCalled();

  fireEvent.click(active);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Voltar a avisar" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Não perturbe/ })).toBeNull());
  notifyTaskFinished(client, failed);
  expect(error).toHaveBeenCalledWith("corrigir o login falhou", expect.objectContaining({ description: expect.stringMatching(/^Problema de rede\. /) }));
});
