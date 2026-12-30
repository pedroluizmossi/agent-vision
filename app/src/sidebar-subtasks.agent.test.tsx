import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task, type TaskCounts, type WorkflowRunItem } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import type { LocalSession } from "@/lib/sessions";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const app: Project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const now = new Date().toISOString();

function makeTask(id: string, prompt: string, extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id, agent: "claude_code", prompt, cwd: app.path, role: null, model: null, autonomy: "full", status: "completed",
    created_at: now, started_at: now, finished_at: now, exit_code: 0, session_id: null, cost_usd: null, summary: null,
    retry_of: null, turns: 1, ...extra,
  };
}

const mother = makeTask("aaaaaaaa-1111-3333-4444-555555555555", "planejar o login");
const codex = makeTask("bbbbbbbb-1111-3333-4444-555555555555", "parte do codex", { agent: "codex", parent_id: mother.id, root_id: mother.id });
const omp = makeTask("cccccccc-1111-3333-4444-555555555555", "parte do omp", {
  agent: "omp", status: "running", finished_at: null, parent_id: mother.id, root_id: mother.id,
});
// A mãe desta não está carregada: continua solta na lista.
const orphan = makeTask("dddddddd-1111-3333-4444-555555555555", "subtarefa órfã", { parent_id: "eeeeeeee", root_id: "eeeeeeee" });

const session = (id: string, title: string, task_id: string | null = null): LocalSession =>
  ({ id, agent: "codex", title, cwd: app.path, updated_at_ms: Date.now() - 60 * 60_000, archived: false, task_id });

beforeEach(() => {
  resetSidebarState();
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true } }));
  vi.spyOn(api, "tasks").mockResolvedValue([mother, codex, omp, orphan]);
  vi.spyOn(api, "taskCounts").mockImplementation(async (filter = {}): Promise<TaskCounts> =>
    filter.roots
      ? { ...taskCountsDefaults, completed: 1 }
      : { ...taskCountsDefaults, running: 1, completed: 3 },
  );
  vi.spyOn(api, "labels").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([app]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessionStats").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [session("s1", "sessão minha"), session("s2", "sessão da tarefa", mother.id)],
    unreadable: 0,
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  resetSidebarState();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

const options = (name: string) =>
  within(screen.getByRole("listbox", { name })).getAllByRole("option").map((o) => o.getAttribute("aria-label") ?? o.textContent ?? "");

test("as subtarefas ficam dentro da mãe, recolhidas, e o contador conta só as principais", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  renderApp();
  await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  await waitFor(() => expect(options("Tarefas — meu app")).toHaveLength(3));
  const [first, toggle, last] = options("Tarefas — meu app");
  expect(first).toContain("planejar o login");
  expect(toggle).toBe("Mostrar 2 subtarefas (Rodando)");
  expect(last).toContain("subtarefa órfã");
  expect(screen.getByText("Tarefas · 2")).toBeTruthy();
  expect(api.taskCounts).toHaveBeenCalledWith({ roots: true, chat: "all", chat_kind: "panel" });
  expect(api.taskCounts).not.toHaveBeenCalledWith({ chat: "all", chat_kind: "panel" });

  fireEvent.click(screen.getByRole("option", { name: "Mostrar 2 subtarefas (Rodando)" }));
  await waitFor(() => expect(options("Tarefas — meu app")).toHaveLength(5));
  expect(options("Tarefas — meu app")[1]).toBe("Esconder 2 subtarefas (Rodando)");
  expect(options("Tarefas — meu app").slice(2, 4)).toEqual([expect.stringContaining("parte do codex"), expect.stringContaining("parte do omp")]);
  expect(JSON.parse(localStorage.getItem("av.sidebar")!).subtasks).toEqual({ [mother.id]: true });

  // A sessão que é da tarefa fica de fora por padrão.
  const sessions = await screen.findByRole("listbox", { name: "Sessões — meu app" });
  expect(within(sessions).getAllByRole("option").map((o) => o.textContent)).toEqual([expect.stringContaining("sessão minha")]);
});

test("com as preferências, conta as subtarefas e lista a sessão da tarefa com o selo que leva a ela", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, countSubtasks: true, showTaskSessions: true }));
  const router = renderApp();
  const sessions = await screen.findByRole("listbox", { name: "Sessões — meu app" });
  await waitFor(() => expect(within(sessions).getAllByRole("option")).toHaveLength(2));
  expect(api.taskCounts).toHaveBeenCalledWith({ chat: "all", chat_kind: "panel" });
  expect(vi.mocked(api.taskCounts).mock.calls.some(([filter]) => filter?.roots)).toBe(false);

  const owned = within(sessions).getByRole("option", { name: /sessão da tarefa/ });
  fireEvent.click(within(owned).getByRole("link", { name: "Abrir a tarefa do av dona desta sessão" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${mother.id}`));
});

test("as tarefas de uma execução de workflow ficam numa linha, que abre a execução e se expande sem repetir o nome", async () => {
  const meta = { "workflow-run.id": "r1", "workflow-run.name": "Orquestração padrão" };
  const part = makeTask("11111111-1111-3333-4444-555555555555", "parte", { title: "Orquestração padrão: API · Executar", meta });
  const review = makeTask("22222222-1111-3333-4444-555555555555", "revise", { title: "Orquestração padrão: revisão de API", meta: { ...meta, "workflow-run.review": part.id } });
  const alone = makeTask("33333333-1111-3333-4444-555555555555", "só uma", { title: "Outro: passo", meta: { ...meta, "workflow-run.id": "r2" } });
  vi.mocked(api.tasks).mockResolvedValue([review, part, alone]);
  const run = { id: "r1", workflow: "orchestrate-standard", project: "p1", status: "failed", inputs: { pedido: "Integrar a loja\ncom testes" } };
  vi.spyOn(api, "workflowRuns").mockResolvedValue([run as unknown as WorkflowRunItem]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "workflows").mockResolvedValue([]);
  const router = renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  await within(list).findByRole("option", { name: /^Orquestração padrão/ });
  expect(options("Tarefas — meu app")).toHaveLength(3);
  expect(within(list).queryByText("API · Executar")).toBeNull();
  expect(await within(list).findByText("Integrar a loja"), "o pedido distingue as execuções").toBeTruthy();
  expect(within(list).getByText("Falhou")).toBeTruthy();
  expect(within(list).getByText("Outro: passo"), "a sozinha não vira grupo").toBeTruthy();
  fireEvent.click(within(list).getByRole("option", { name: "Mostrar 2 tarefas da execução (Concluída)" }));
  expect(await within(list).findByText("API · Executar")).toBeTruthy();
  expect(within(list).getByText("revisão de API")).toBeTruthy();
  fireEvent.click(within(list).getByRole("option", { name: /^Orquestração padrão/ }));
  await waitFor(() => expect(router.state.location.href).toMatch(/\/workflows\?.*run=r1/));
});
