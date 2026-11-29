import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const agent = createAgent({ allow: () => true });

const running: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "migrar o banco",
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

const chained: Task = { ...running, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "rodar os testes", status: "queued", started_at: null, after: running.id };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("delegar depois de uma tarefa ativa envia a dependência e a tarefa mostra a espera", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === chained.id ? chained : running));
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockImplementation(async (id) => [id === chained.id ? chained : running]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chained);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  await screen.findByRole("dialog", { name: "Delegar tarefa" });
  {
    const result = await agent.act({
      steps: [
        { ref: "Instruções", action: "setValue", args: ["rodar os testes"] },
        { ref: "Começar depois de", action: "setValue", args: [running.id] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(screen.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ prompt: "rodar os testes", after: running.id });

  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${chained.id}`));
  const after = await screen.findByText("Começa depois de");
  const dd = within(after.nextElementSibling as HTMLElement);
  expect(dd.getByRole("link", { name: "aaaaaaaa" })).toBeTruthy();
  expect(dd.getByText("esperando ela terminar")).toBeTruthy();
});
