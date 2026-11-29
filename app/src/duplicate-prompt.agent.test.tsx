import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const running: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "Corrigir a paginação da lista de tarefas", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "edit", status: "running", created_at: new Date().toISOString(), started_at: new Date().toISOString(),
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};

async function openDelegate(settings: Record<string, unknown>) {
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "task").mockResolvedValue(running);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...running, id: "99999999-0000-0000-0000-000000000000", status: "queued" });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, ...settings }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["  corrigir a PAGINACAO da lista   de tarefas "] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  return { dialog, submit };
}

test("avisa de pedido parecido rodando no mesmo projeto, sem bloquear o envio", async () => {
  const { dialog, submit } = await openDelegate({});
  const warning = await dialog.findByText("Já existe uma tarefa parecida rodando neste projeto");
  const status = warning.closest("[role=status]")!;
  expect(status.querySelector("a")?.getAttribute("href")).toBe(`#/tasks/${running.id}`);
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
});

test("sem aviso com a preferência desligada", async () => {
  const { dialog } = await openDelegate({ warnDuplicatePrompt: false });
  await new Promise((resolve) => setTimeout(resolve, 400));
  expect(dialog.queryByText("Já existe uma tarefa parecida rodando neste projeto")).toBeNull();
});
