import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { recentPrompts, stepHistory } from "@/lib/prompt-history";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "rodar os testes",
  cwd: "/projetos/meu app",
  role: null,
  model: null,
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-24T02:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: 0,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};
const tasks: Task[] = [
  base,
  { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "Rodar  os testes " },
  { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "subtarefa", parent_id: base.id },
  { ...base, id: "dddddddd-2222-3333-4444-555555555555", prompt: "revisar o último commit\ncom calma" },
];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("prompts recentes sem repetição e sem subtarefas; passo do histórico fica nos limites", () => {
  expect(recentPrompts(tasks)).toEqual(["rodar os testes", "revisar o último commit\ncom calma"]);
  expect(stepHistory(-1, 1, 2)).toBe(0);
  expect(stepHistory(1, 1, 2)).toBe(1);
  expect(stepHistory(0, -1, 2)).toBe(-1);
  expect(stepHistory(-1, -1, 2)).toBe(-1);
});

test("setas percorrem os prompts recentes e o rascunho fica guardado", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 3, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  const field = dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  await dialog.findByRole("button", { name: "Prompts recentes" });
  fireEvent.keyDown(field, { key: "ArrowUp" });
  expect(field.value).toBe("rodar os testes");
  fireEvent.keyDown(field, { key: "ArrowUp" });
  expect(field.value).toBe("revisar o último commit\ncom calma");
  fireEvent.keyDown(field, { key: "ArrowDown" });
  fireEvent.keyDown(field, { key: "ArrowDown" });
  expect(field.value).toBe("");

  fireEvent.click(dialog.getByRole("button", { name: "Prompts recentes" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "revisar o último commit" }));
  await waitFor(() => expect(field.value).toBe("revisar o último commit\ncom calma"));
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.delegateDraft")!)).toBe("revisar o último commit\ncom calma"));
});
