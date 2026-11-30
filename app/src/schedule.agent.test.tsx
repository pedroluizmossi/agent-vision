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

test("agendar envia o horário e a repetição, e a tarefa mostra quando roda", async () => {
  const later = new Date(Date.now() + 2 * 86_400_000);
  later.setHours(22, 0, 0, 0);
  const pad = (n: number) => String(n).padStart(2, "0");
  const local = `${later.getFullYear()}-${pad(later.getMonth() + 1)}-${pad(later.getDate())}T22:00`;
  const scheduled: Task = { ...taskDefaults,
    id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "rodar os testes noturnos", cwd: "/projetos/meu app",
    role: null, model: null, autonomy: "edit", status: "queued", created_at: new Date().toISOString(), started_at: null,
    finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
    start_at: later.toISOString(), repeat_daily: true,
  };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(scheduled);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([scheduled]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 1, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(scheduled);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  fireEvent.click(dialog.getByRole("radio", { name: "Agendar" }));
  fireEvent.change(dialog.getByLabelText("Data e hora"), { target: { value: local } });
  fireEvent.click(dialog.getByRole("checkbox", { name: "Repetir todo dia" }));
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["rodar os testes noturnos"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ start_at: later.toISOString(), repeat_daily: true });
  const meta = await screen.findByText("Agendada para");
  expect(meta.nextElementSibling?.textContent).toContain("(todo dia)");

  // Horário no passado não deixa enviar.
  fireEvent.click(screen.getByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const again = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  fireEvent.click(again.getByRole("radio", { name: "Agendar" }));
  fireEvent.change(again.getByLabelText("Data e hora"), { target: { value: "2020-01-01T10:00" } });
  expect(again.getByText("Escolha um horário nos próximos 31 dias.")).toBeTruthy();
});
