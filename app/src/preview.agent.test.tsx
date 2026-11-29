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

test("a prévia mostra as instruções finais e o comando antes de enviar", async () => {
  const scheduled: Task = { ...taskDefaults,
    id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "rodar os testes noturnos", cwd: "/projetos/meu app",
    role: null, model: null, autonomy: "edit", status: "queued", created_at: new Date().toISOString(), started_at: null,
    finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
    criteria: ["os testes passam", "sem warnings"],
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
  const preview = vi.spyOn(api, "previewTask").mockResolvedValue({
    instructions: "Critérios de aceite:\n- os testes passam", role: null, cwd: "/projetos/meu app",
    program: "/bin/claude", args: ["-p", "--permission-mode", "acceptEdits", "--append-system-prompt", "Critérios de aceite"], stdin: "x",
    labels: ["noturno", "testes"],
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  {
    const result = await agent.act({ steps: [{ ref: "Critérios de aceite (um por linha)", action: "setValue", args: ["os testes passam\n\n sem warnings "] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["rodar os testes noturnos"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "O que o agent vai receber" }));
  await waitFor(() => expect(preview).toHaveBeenCalled());
  expect(preview.mock.calls[0][0]).toMatchObject({ criteria: ["os testes passam", "sem warnings"] });
  expect((await dialog.findByLabelText("Instruções de sistema (preset, critérios de aceite e projeto)")).textContent).toContain("os testes passam");
  expect(dialog.getByLabelText("Comando da CLI").textContent).toBe('/bin/claude -p --permission-mode acceptEdits --append-system-prompt "Critérios de aceite"');
  expect(dialog.getByLabelText("Etiquetas automáticas:").textContent).toBe("noturno, testes");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  fireEvent.click(dialog.getByRole("button", { name: "Copiar" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith(dialog.getByLabelText("Comando da CLI").textContent));
  expect(submit).not.toHaveBeenCalled();
});
