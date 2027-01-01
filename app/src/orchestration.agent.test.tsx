import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterContextProvider, RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type PlanState, type PlannedWorkItem, type Project } from "@/api";
import { PlanPanel } from "@/components/PlanPanel";
import { PlanInspector } from "@/components/orchestration/PlanInspector";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const projects: Project[] = [
  { id: "p1", name: "hub-app-rust", path: "/home/dev/hub-app-rust", created_at: "2026-12-01T00:00:00Z" },
];

const baseItem = (overrides: Partial<PlannedWorkItem>): PlannedWorkItem => ({
  id: "w-1",
  project_id: "p1",
  kind: "task",
  status: "open",
  execution_id: null,
  note: null,
  evidence: [],
  accepted_at: null,
  revision: 1,
  title: "Item",
  description: "",
  parent_id: null,
  criteria: [],
  dependencies: [],
  review_required: false,
  integration_required: false,
  diagnose_first: false,
  ...overrides,
});

const lead = baseItem({
  id: "w-lead",
  kind: "feature",
  title: "To-do rápido: prioridades e filtros inteligentes",
  status: "in_progress",
  execution_id: "t-lead",
});

const item1 = baseItem({
  id: "w-1",
  title: "Domínio e persistência (Rust)",
  status: "accepted",
  execution_id: "t-1",
  parent_id: "w-lead",
  criteria: ["Schema salvo em SQLite"],
  evidence: ["Passou nos testes de persistência"],
  accepted_at: "2026-12-19T10:00:00Z",
  revision: 2,
});

const item2 = baseItem({
  id: "w-2",
  title: "Testes e regressões",
  status: "in_review",
  execution_id: "t-2",
  parent_id: "w-lead",
  dependencies: ["w-1"],
  criteria: ["Cobrir filtros combinados", "Zero regressões"],
  evidence: ["Filtros cobertos", ""],
  note: "Aguardando aceite final",
  revision: 3,
});

const plan: PlanState = {
  version: "3",
  next: "paused",
  decisions: ["paused"],
  spent: 22.69,
  unknown: false,
  required: false,
  verifying: false,
  verified: false,
  proof: null,
  policy: { paused: true, check: null },
  lead,
  items: [item1, item2],
  stages: {},
  tasks: [
    { id: "t-lead", parent: null, agent: "claude_code", role: "Coordenador", status: "review", turns: 8, cost: 6.5, branch: "av/lead", commit: null, worktree: "active", asking: false, tool: null, review: null, previous: null },
    { id: "t-1", parent: "t-lead", agent: "claude_code", role: "Implementador", status: "completed", turns: 5, cost: 8.1, branch: "av/t1", commit: "abc12345", worktree: "merged", asking: false, tool: null, review: null, previous: null },
    { id: "t-2", parent: "t-lead", agent: "claude_code", role: "Revisor", status: "completed", turns: 4, cost: 8.09, branch: "av/t2", commit: "def67890", worktree: "merged", asking: false, tool: null, review: null, previous: null },
  ],
  history: [{ at: "2026-12-20T12:00:00Z", detail: { action: "pause" } }],
  steps: [],
  outcomes: [{ at: "2026-12-20T11:30:00Z", item: "w-2", event: "review_approved", agent: "claude_code", execution: "t-2" }],
};

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [lead, item1, item2], executions: [], links: [] });
  vi.spyOn(api, "planState").mockResolvedValue(plan);
});

afterEach(() => vi.unstubAllGlobals());

function renderOrchestration() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/orchestration"] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return queryClient;
}

test("central de orquestração mostra plano selecionado, barra segmentada, entregas e detalhes do nó", async () => {
  renderOrchestration();
  const section = within(await screen.findByRole("region", { name: "Central de orquestração" }));
  await section.findByRole("heading", { name: "To-do rápido: prioridades e filtros inteligentes" });

  // Clica no segmento de "Testes e regressões" na barra segmentada para abrir o inspetor da entrega.
  const segment = section.getByRole("button", { name: /Testes e regressões/ });
  fireEvent.click(segment);

  const inspector = within(await section.findByRole("complementary", { name: "Testes e regressões" }));
  expect(inspector.getByText("Cobrir filtros combinados")).toBeTruthy();
  expect(inspector.getByText("Aguardando aceite final")).toBeTruthy();
  expect(inspector.getByRole("link", { name: "Abrir tarefa" }).getAttribute("href")).toContain("/tasks/t-2");

  // Volta ao coordenador e vê a timeline com os eventos do plano.
  fireEvent.click(inspector.getByRole("button", { name: "Voltar ao coordenador" }));
  const leadPanel = within(await section.findByRole("complementary", { name: "Coordenador" }));
  expect(leadPanel.getByText(/A revisão aprovou/)).toBeTruthy();

  // Alterna para visão de entregas.
  fireEvent.click(section.getByRole("radio", { name: "Entregas" }));
  await waitFor(() => expect(section.getByText("Domínio e persistência (Rust)")).toBeTruthy());
});

test("a entrega mostra a ficha da última revisão, com os problemas e o caminho até ela", async () => {
  vi.spyOn(api, "planState").mockResolvedValue({ ...plan, stages: { "w-2": "changes" }, reviews: { "w-2": { reviewer: "t-9", form: {
    approved: false, checked: ["cargo test: 3 falhas"],
    findings: [{ severity: "high", problem: "O filtro some ao recarregar", file: "src/filtro.ts", line: 42, fix: "Ler do endereço" }],
  } } } });
  renderOrchestration();
  const section = within(await screen.findByRole("region", { name: "Central de orquestração" }));
  fireEvent.click(await section.findByRole("button", { name: /Testes e regressões/ }));
  const inspector = within(await section.findByRole("complementary", { name: "Testes e regressões" }));
  const review = within(inspector.getByRole("region", { name: "Resultado da revisão" }));
  for (const text of ["Precisa de mudanças", "· 1 problema", "Grave", "O filtro some ao recarregar", "src/filtro.ts:42", "Conserto: Ler do endereço", "cargo test: 3 falhas"]) {
    expect(review.getByText(text)).toBeTruthy();
  }
  expect(inspector.getByRole("link", { name: "Abrir a revisão" }).getAttribute("href")).toContain("/tasks/t-9");
});

test("falha na lista mostra o erro com Tentar de novo, e não a central vazia", async () => {
  const overview = vi.spyOn(api, "plannedWorkOverview").mockRejectedValue(new Error("fora do ar"));
  renderOrchestration();
  const section = within(await screen.findByRole("region", { name: "Central de orquestração" }));
  const alert = await section.findByRole("alert");
  expect(alert.textContent).toContain("Não foi possível carregar os planos.");
  expect(section.queryByText("Nenhum plano aberto neste escopo")).toBeNull();
  expect(section.queryByText("Carregando planos…")).toBeNull();

  overview.mockResolvedValue({ items: [lead, item1, item2], executions: [], links: [] });
  fireEvent.click(within(alert).getByRole("button", { name: "Tentar de novo" }));
  await section.findByRole("heading", { name: lead.title });
  expect(section.queryByRole("alert")).toBeNull();
});

test("falha num plano mostra o erro dele com Tentar de novo, em vez de carregando", async () => {
  const state = vi.spyOn(api, "planState").mockRejectedValue(new Error("fora do ar"));
  renderOrchestration();
  const section = within(await screen.findByRole("region", { name: "Central de orquestração" }));
  const alert = await section.findByRole("alert");
  expect(alert.textContent).toContain("Não foi possível ler este plano.");
  expect(section.queryByText("Carregando planos…")).toBeNull();

  // Sem ler o plano, "nenhuma decisão pendente" seria um palpite.
  fireEvent.click(section.getByRole("button", { name: /Pedem atenção/ }));
  expect((await section.findByRole("alert")).textContent).toContain("Não foi possível ler todos os planos");
  expect(section.queryByText("Nenhuma decisão pendente")).toBeNull();
  fireEvent.click(section.getByRole("button", { name: /Em aberto/ }));

  // A nova tentativa em andamento não volta para "carregando".
  let answer!: (value: PlanState) => void;
  state.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
  const before = state.mock.calls.length;
  fireEvent.click(section.getByRole("button", { name: "Tentar de novo" }));
  await waitFor(() => expect(state.mock.calls.length).toBeGreaterThan(before));
  expect(section.queryByText("Carregando planos…")).toBeNull();
  answer(plan);
  await section.findByRole("heading", { name: lead.title });
  expect(section.queryByRole("alert")).toBeNull();
});

test("enquanto a lista não chega, a central mostra carregando, sem erro nem vazio", async () => {
  vi.spyOn(api, "plannedWorkOverview").mockReturnValue(new Promise(() => {}));
  renderOrchestration();
  const section = within(await screen.findByRole("region", { name: "Central de orquestração" }));
  expect(await section.findByText("Carregando planos…")).toBeTruthy();
  expect(section.queryByRole("alert")).toBeNull();
  expect(section.queryByText("Nenhum plano aberto neste escopo")).toBeNull();
});

test("se a leitura seguinte falha, o plano continua na tela com o aviso", async () => {
  const state = vi.spyOn(api, "planState").mockResolvedValue(plan);
  const client = renderOrchestration();
  const section = within(await screen.findByRole("region", { name: "Central de orquestração" }));
  await section.findByRole("heading", { name: lead.title });
  state.mockRejectedValue(new Error("fora do ar"));
  await act(() => client.invalidateQueries({ queryKey: ["planned-work", "plan"] }));
  expect((await section.findByRole("alert")).textContent).toContain("pode estar desatualizado");
  expect(section.getByRole("heading", { name: lead.title })).toBeTruthy();
});

test("trocar de plano não leva a orientação nem a confirmação de cancelar para o outro", async () => {
  const other = { ...lead, id: "w-outro", title: "Trocar o banco", execution_id: "t-outro" };
  const running: PlanState = { ...plan, next: "work", decisions: [], policy: { paused: false, check: null } };
  vi.mocked(api.plannedWorkOverview).mockResolvedValue({ items: [lead, item1, item2, other], executions: [], links: [] } as never);
  vi.mocked(api.planState).mockImplementation(async (id) => (id === "t-outro" ? { ...running, lead: other, items: [], tasks: [] } : running));
  renderOrchestration();
  const pick = async (name: RegExp) => fireEvent.click((await screen.findAllByRole("button", { name }))[0]!);
  await pick(/To-do rápido/);
  const inspector = async () => within(await screen.findByRole("complementary", { name: "Coordenador" }));
  fireEvent.input((await inspector()).getByRole("textbox"), { target: { value: "troque o banco" } });
  fireEvent.click((await inspector()).getByRole("button", { name: "Cancelar plano" }));
  expect((await inspector()).getByRole("button", { name: "Voltar" })).toBeTruthy();

  await pick(/Trocar o banco/);
  await screen.findByRole("heading", { name: "Trocar o banco" });
  expect((await inspector()).getByRole<HTMLInputElement>("textbox").value).toBe("");
  expect((await inspector()).queryByRole("button", { name: "Voltar" })).toBeNull();
});

test.each([
  ["no painel da conversa", <PlanPanel id="t-lead" />],
  ["no inspetor da central", <PlanInspector planId="t-lead" plan={plan} selectedId="__lead__" onSelect={() => {}} />],
])("retomar o plano %s não apaga a orientação que está sendo escrita; enviar apaga", async (_, view) => {
  await i18n.changeLanguage("pt-BR");
  const running: PlanState = { ...plan, version: "4", next: "work", decisions: [], policy: { paused: false, check: null } };
  const command = vi.spyOn(api, "planCommand").mockImplementation(async () => {
    vi.mocked(api.planState).mockResolvedValue(running);
    return running;
  });
  vi.spyOn(api, "orchestrationProfiles").mockResolvedValue([]);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  const wrap = (node: ReactNode) => (
    <QueryClientProvider client={client}><RouterContextProvider router={router}>{node}</RouterContextProvider></QueryClientProvider>
  );
  const page = render(wrap(view));
  if (!screen.queryByRole("textbox")) fireEvent.click((await screen.findAllByRole("button"))[0]!);
  const field = await screen.findByRole<HTMLInputElement>("textbox");
  fireEvent.input(field, { target: { value: "troque o banco" } });
  fireEvent.click(screen.getByRole("button", { name: "Retomar plano" }));
  await waitFor(() => expect(command).toHaveBeenCalledWith("t-lead", expect.objectContaining({ action: "resume" })));
  // A central entrega o plano novo ao inspetor por propriedade; o painel lê do cache.
  if (view.type === PlanInspector) page.rerender(wrap(<PlanInspector planId="t-lead" plan={running} selectedId="__lead__" onSelect={() => {}} />));
  const send = await screen.findByRole("button", { name: "Redirecionar" });
  await waitFor(() => expect(send).toHaveProperty("disabled", false));
  expect(field.value).toBe("troque o banco");
  fireEvent.click(send);
  await waitFor(() => expect(command).toHaveBeenLastCalledWith("t-lead", expect.objectContaining({ action: "redirect", value: "troque o banco" })));
  await waitFor(() => expect(field.value).toBe(""));
});
