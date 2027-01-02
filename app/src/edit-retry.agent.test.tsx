import { chooseMore } from "@/test/task-actions";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrigir o login quebrado",
  cwd: "/projetos/meu app",
  role: "implementador",
  model: "gpt-6.2-sol",
  effort: "high",
  autonomy: "read_only",
  isolated: false,
  status: "failed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:01:00Z",
  exit_code: 1,
  session_id: null,
  cost_usd: null,
  summary: "falhou",
  retry_of: null,
  turns: 1,
  criteria: ["passa no CI"],
  auto_retry: 2,
  timeout_secs: 7200,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("editar e reenviar abre o Delegar com a tarefa de origem", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, failed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p0", name: "outro", path: "/projetos/outro", created_at: "2026-11-24T00:00:00Z" },
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "novo", status: "queued" });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "claude_code" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  await screen.findByRole("button", { name: "Mais" });
  await waitFor(() => expect(screen.getByRole("button", { name: "Novo trabalho" })).toHaveProperty("disabled", false));
  await chooseMore("Editar e reenviar");
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await waitFor(() =>
    expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" }).value).toBe(task.prompt),
  );
  expect(dialog.getByRole("radio", { name: /Codex/ }).getAttribute("aria-checked")).toBe("true");
  expect(dialog.getByRole("radio", { name: "Somente leitura" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({
    agent: "codex",
    prompt: task.prompt,
    cwd: "/projetos/meu app",
    role: "implementador",
    model: "gpt-6.2-sol",
    effort: "high",
    autonomy: "read_only",
    criteria: ["passa no CI"],
    auto_retry: 2,
    timeout_secs: 7200,
  });
});
