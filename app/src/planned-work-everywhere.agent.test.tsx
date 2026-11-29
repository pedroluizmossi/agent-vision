// O planejamento (épicos, features e tarefas) fora da tela do backlog: lateral, execução, quadro,
// mural, paleta, início e uso, cada um com a configuração que o desliga.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type PlannedWorkItem, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "Meu app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" };
const execution: Task = {
  ...taskDefaults,
  id: "00000000-2222-3333-4444-555555555555",
  agent: "claude_code", prompt: "Criar o índice de busca", cwd: project.path, autonomy: "edit", status: "running",
  created_at: "2026-11-24T00:00:00Z", started_at: "2026-11-24T00:00:00Z", finished_at: null, exit_code: null,
  session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};

function item(fields: Pick<PlannedWorkItem, "id" | "title"> & Partial<PlannedWorkItem>): PlannedWorkItem {
  return {
    project_id: project.id, kind: "task", parent_id: null, description: "", criteria: [], dependencies: [],
    review_required: false, integration_required: false, status: "open", execution_id: null,
    note: null, evidence: [], accepted_at: null, revision: 1, ...fields,
  };
}

const epic = item({ id: "epic", kind: "epic", title: "Busca melhor", status: "in_progress" });
const feature = item({ id: "feature", kind: "feature", parent_id: "epic", title: "Índice invertido", status: "in_progress" });
const indexTask = item({ id: "task", parent_id: "feature", title: "Montar o índice", status: "in_progress", execution_id: execution.id, criteria: ["rápido"] });
const reviewTask = item({ id: "review", parent_id: "feature", title: "Ranking por relevância", status: "in_review" });
const doneTask = item({ id: "done", parent_id: "feature", title: "Tokenizador", status: "accepted" });
const items = [epic, feature, indexTask, reviewTask, doneTask];

function settings(extra: Record<string, unknown> = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "claude_code", ...extra }));
}

beforeEach(() => {
  settings();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([execution]);
  vi.spyOn(api, "task").mockResolvedValue(execution);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "plannedWork").mockResolvedValue(items);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({
    items,
    executions: [{ execution_id: execution.id, item_id: indexTask.id }],
  });
  vi.spyOn(api, "plannedWorkExternalLink").mockResolvedValue(null);
  vi.spyOn(api, "plannedWorkPolicies").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("a lateral mostra o backlog do projeto e abre o item escolhido no backlog", async () => {
  const router = renderApp("/");
  // Aceitos saem da lateral por padrão; os quatro em aberto contam.
  const tree = await screen.findByRole("tree", { name: "Backlog de Meu app" });
  expect(screen.getByText("Backlog · 4")).toBeTruthy();
  expect(within(tree).getByText("Busca melhor")).toBeTruthy();
  expect(within(tree).getByText("Índice invertido")).toBeTruthy();
  expect(within(tree).queryByText("Tokenizador")).toBeNull();

  fireEvent.click(within(tree).getByText("Índice invertido"));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/projects/${project.id}/backlog`));
  expect(router.state.location.search).toMatchObject({ item: "feature" });
});

test("a lateral esconde o backlog com a opção desligada", async () => {
  settings({ sidebarBacklog: false });
  renderApp("/");
  await screen.findByText("Criar o índice de busca");
  expect(screen.queryByRole("tree", { name: "Backlog de Meu app" })).toBeNull();
});

test("a lateral mantém os aceitos quando a opção pede", async () => {
  settings({ sidebarBacklogAccepted: true });
  renderApp("/");
  const tree = await screen.findByRole("tree", { name: "Backlog de Meu app" });
  fireEvent.click(within(tree).getAllByRole("treeitem").findLast((row) => row.textContent?.includes("Índice invertido"))!.querySelector("[data-slot='tree-indicator']")!);
  expect(await within(tree).findByText("Tokenizador")).toBeTruthy();
});

test("a tela da execução mostra o caminho épico › feature › tarefa com o estado do item", async () => {
  renderApp(`/tasks/${execution.id}`);
  const trail = await screen.findByRole("navigation", { name: "Item planejado" });
  expect(within(trail).getByText("Busca melhor")).toBeTruthy();
  expect(within(trail).getByText("Índice invertido")).toBeTruthy();
  expect(within(trail).getByText("Montar o índice")).toBeTruthy();
  expect(within(trail).getByText("Em andamento")).toBeTruthy();
});

test("o caminho da execução segue a configuração: só feature › tarefa, ou nada", async () => {
  settings({ workTrail: "parent" });
  renderApp(`/tasks/${execution.id}`);
  const trail = await screen.findByRole("navigation", { name: "Item planejado" });
  expect(within(trail).queryByText("Busca melhor")).toBeNull();
  expect(within(trail).getByText("Índice invertido")).toBeTruthy();
});

test("sem caminho quando a opção esconde", async () => {
  settings({ workTrail: "off" });
  renderApp(`/tasks/${execution.id}`);
  await screen.findByRole("heading", { name: "Criar o índice de busca" });
  await waitFor(() => expect(api.plannedWorkOverview).toHaveBeenCalled());
  expect(screen.queryByRole("navigation", { name: "Item planejado" })).toBeNull();
});

test("o quadro alterna para o planejamento, com os itens nas colunas do estado e o nível escolhido", async () => {
  renderApp("/board");
  fireEvent.click(await screen.findByRole("radio", { name: "Planejamento" }));
  const review = await screen.findByRole("region", { name: "Em revisão" });
  expect(within(review).getByText("Ranking por relevância")).toBeTruthy();
  const progress = screen.getByRole("region", { name: "Em andamento" });
  expect(within(progress).getByText("Montar o índice")).toBeTruthy();
  expect(within(progress).getByText("1 critério")).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Aceito" })).getByText("Tokenizador")).toBeTruthy();
  // Os filtros de execução saem: não valem para itens planejados.
  expect(screen.queryByRole("combobox", { name: "Agent" })).toBeNull();

  fireEvent.click(screen.getByRole("radio", { name: "Features" }));
  expect(await within(screen.getByRole("region", { name: "Em andamento" })).findByText("1/3 aceitos")).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.board")!)).toMatchObject({ content: "planned", plannedKind: "feature" });
});

test("o cartão do quadro mostra a feature da execução", async () => {
  renderApp("/board");
  const card = await screen.findByRole("region", { name: "Rodando" });
  expect(await within(card).findByText("Índice invertido")).toBeTruthy();
});

test("a paleta encontra itens planejados e abre o backlog no item", async () => {
  const router = renderApp("/");
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  fireEvent.change(await screen.findByRole("combobox", { name: /comando/i }), { target: { value: "ranking" } });
  const option = await screen.findByRole("option", { name: /Ranking por relevância/ });
  fireEvent.click(option);
  await waitFor(() => expect(router.state.location.pathname).toBe(`/projects/${project.id}/backlog`));
  expect(router.state.location.search).toMatchObject({ item: "review" });
});

test("a tela inicial lista o planejamento que espera revisão", async () => {
  renderApp("/");
  const block = await screen.findByRole("region", { name: "Planejamento esperando você" });
  expect(await within(block).findByText("Ranking por relevância")).toBeTruthy();
  expect(within(block).queryByText("Montar o índice")).toBeNull();
});

test("a tela Uso soma o gasto por feature e troca o nível", async () => {
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "usageHistorySummary").mockResolvedValue({
    coverage: [],
    deliveries: {
      completed_executions: 0, spent_usd: null, api_equivalent_usd: null, unpriced_observations: 0,
      attempts_without_usage: 0, failed_spent_usd: null, cancelled_spent_usd: null, retry_spent_usd: null,
      accepted_work_items: 0, accepted_spent_usd: null, accepted_api_equivalent_usd: null,
      accepted_unpriced_observations: 0, accepted_without_usage: 0,
    },
    work: [
      { kind: "epic", id: "epic", spent_usd: 5, api_equivalent_usd: null, observations: 2, unpriced_observations: 0 },
      { kind: "feature", id: "feature", spent_usd: 5, api_equivalent_usd: null, observations: 2, unpriced_observations: 0 },
      { kind: "task", id: "task", spent_usd: 3, api_equivalent_usd: null, observations: 1, unpriced_observations: 0 },
      { kind: "task", id: "sumiu", spent_usd: 2, api_equivalent_usd: null, observations: 1, unpriced_observations: 0 },
    ],
  });
  renderApp("/usage");
  const panel = await screen.findByRole("region", { name: "Gasto por item planejado" });
  expect(within(panel).getByText("Índice invertido")).toBeTruthy();
  expect(within(panel).queryByText("Montar o índice")).toBeNull();
  fireEvent.click(within(panel).getByRole("radio", { name: "Tarefas" }));
  expect(await within(panel).findByText("Montar o índice")).toBeTruthy();
  expect(within(panel).getByText("Item removido")).toBeTruthy();
});

test("a tela Uso esconde o gasto por item com a opção desligada", async () => {
  settings({ workInUsage: false });
  vi.spyOn(api, "usage").mockResolvedValue([]);
  renderApp("/usage");
  await screen.findByRole("heading", { level: 1 });
  expect(screen.queryByRole("region", { name: "Gasto por item planejado" })).toBeNull();
});
