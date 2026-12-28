import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type ModelInfo, type PlannedWorkItem, type PlannedWorkPolicy, type Project, type Task } from "@/api";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const project: Project = { id: "p1", name: "Meu app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" };
const technicalExecution: Task = {
  ...taskDefaults,
  id: "00000000-2222-3333-4444-555555555555",
  agent: "claude_code", prompt: "Implementar busca", cwd: project.path, autonomy: "full", status: "completed",
  created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: 0,
  session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};

function item(fields: Pick<PlannedWorkItem, "id" | "title"> & Partial<PlannedWorkItem>): PlannedWorkItem {
  return {
    project_id: project.id, kind: "task", parent_id: null, description: "", criteria: [], dependencies: [],
    review_required: false, integration_required: false, status: "open", execution_id: null,
    note: null, evidence: [], accepted_at: null, revision: 1, ...fields,
  };
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, agent: "claude_code", showModelBenchmarks: false }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(technicalExecution);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  const backlog = vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  vi.spyOn(api, "plannedWorkOverview").mockImplementation(async () => {
    const items = await backlog(project.id);
    return {
      items,
      executions: items.flatMap(({ id, execution_id }) => (execution_id ? [{ item_id: id, execution_id }] : [])),
      links: [],
    };
  });
  vi.spyOn(api, "plannedWorkExternalLink").mockResolvedValue(null);
  vi.spyOn(api, "plannedWorkPolicies").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const PLAN = `/board/${project.id}?view=plan`;
const tree = async () => within(await screen.findByRole("region", { name: "Hierarquia do trabalho" }));
const details = async (title: string) => within(await screen.findByRole("region", { name: title }));

function renderApp(path = PLAN) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("Novo trabalho oferece criação sem executar agent e leva ao Plano do projeto escolhido", async () => {
  const other = { ...project, id: "p2", path: "/home/dev/other", name: "Outro projeto" };
  vi.mocked(api.projects).mockResolvedValue([project, other]);
  const created = item({ id: "epic", title: "Melhorar busca", kind: "epic", project_id: other.id });
  const backlog = vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  const create = vi.spyOn(api, "createPlannedWork").mockImplementation(async () => {
    backlog.mockResolvedValue([created]);
    return created;
  });
  const delegate = vi.spyOn(api, "submit");
  const router = renderApp("/");

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  const menu = within(await screen.findByRole("menu"));
  expect(menu.getByRole("menuitem", { name: "Delegar tarefa" })).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(menu.getByRole("menuitem", { name: "Novo item de trabalho" }));

  const dialog = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  expect(dialog.queryByRole("button", { name: "Salvar item de trabalho" })).toBeNull();
  const chosen = await agent.act({ steps: [{ ref: "Projeto do item", action: "setValue", args: [other.name] }] });
  expect(chosen.ok, chosen.error?.message).toBe(true);
  await dialog.findByRole("textbox", { name: "Título" });
  const filled = await agent.act({ steps: [
    { ref: "Tipo de item", action: "setValue", args: ["Épico"] },
    { ref: "Título", action: "setValue", args: [created.title] },
  ] });
  expect(filled.ok, filled.error?.message).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/board/${other.id}`));
  expect(router.state.location.search).toMatchObject({ view: "plan", item: created.id });
  expect(create).toHaveBeenCalledWith(other.id, expect.objectContaining({ kind: "epic", title: created.title }));
  expect(delegate).not.toHaveBeenCalled();
  expect(await (await tree()).findByRole("button", { name: created.title })).toBeTruthy();
});

test("abre o backlog no projeto, cria tarefa na feature e permite movê-la sem alterar o tipo", async () => {
  const epic = item({ id: "epic", title: "Experiência de busca", kind: "epic" });
  const feature = item({ id: "feature", title: "Busca do catálogo", kind: "feature", parent_id: epic.id });
  const dependency = item({ id: "base", title: "Preparar catálogo" });
  let items = [epic, feature, dependency];
  vi.spyOn(api, "plannedWork").mockImplementation(async () => items);
  const create = vi.spyOn(api, "createPlannedWork").mockImplementation(async (_project, fields) => {
    const created = item({ ...fields, id: "new" });
    items = [...items, created];
    return created;
  });
  const edit = vi.spyOn(api, "updatePlannedWork").mockImplementation(async (_project, id, fields) => {
    const updated = item({ ...items.find((candidate) => candidate.id === id), ...fields, id });
    items = items.map((candidate) => candidate.id === id ? updated : candidate);
    return updated;
  });
  renderApp(`/projects/${project.id}`);
  fireEvent.click(await screen.findByText("Backlog do projeto"));
  const plan = await tree();
  const featureRow = (await plan.findByRole("button", { name: feature.title })).closest("li")!;
  expect(plan.getByRole("button", { name: epic.title }).closest("li")!.contains(featureRow)).toBe(true);

  fireEvent.click(plan.getByRole("button", { name: "Novo item de trabalho" }));
  const editor = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  expect(editor.getByRole("button", { name: "Salvar item de trabalho" })).toHaveProperty("disabled", true);
  const fill = await agent.act({ steps: [
    { ref: "Título", action: "setValue", args: ["Implementar busca"] },
    { ref: "Item pai", action: "setValue", args: ["Feature: Busca do catálogo"] },
    { ref: "Critérios de aceite", action: "setValue", args: ["Aceita acentos\nMostra resultados"] },
  ] });
  expect(fill.ok, fill.error?.message).toBe(true);
  const review = editor.getByRole("checkbox", { name: "Exigir revisão antes do aceite" });
  fireEvent.click(review);
  expect(review.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(editor.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(project.id, expect.objectContaining({
    kind: "task", parent_id: feature.id, title: "Implementar busca", criteria: ["Aceita acentos", "Mostra resultados"], review_required: true,
  })));
  const created = await within(featureRow).findByRole("button", { name: "Implementar busca" });
  await waitFor(() => expect(created.getAttribute("aria-current")).toBe("true"));

  fireEvent.click(await screen.findByRole("button", { name: "Editar item de trabalho" }));
  const editDialog = within(await screen.findByRole("dialog", { name: "Editar item de trabalho" }));
  const move = await agent.act({ steps: [{ ref: "Item pai", action: "setValue", args: ["Sem item pai"] }] });
  expect(move.ok, move.error?.message).toBe(true);
  fireEvent.click(editDialog.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(edit).toHaveBeenCalledWith(project.id, "new", expect.objectContaining({ parent_id: null })));
  expect(edit.mock.calls[0]?.[2]).not.toHaveProperty("kind");
  await waitFor(() => expect(featureRow.contains(plan.getByRole("button", { name: "Implementar busca" }))).toBe(false));
});

test("os insights acompanham título, critérios, dependências, tipo e filhos do rascunho", async () => {
  const pending = item({ id: "base", title: "Preparar catálogo", status: "in_review" });
  vi.spyOn(api, "plannedWork").mockResolvedValue([pending]);
  renderApp();
  await (await tree()).findByRole("button", { name: pending.title });
  fireEvent.click(screen.getByRole("button", { name: "Novo item de trabalho" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  const label = { name: "Insights do item" };
  const panel = () => within(dialog.getByRole("region", label));

  expect(panel().getByText("Adicione critérios de aceite.")).toBeTruthy();
  fireEvent.input(dialog.getByRole("textbox", { name: "Critérios de aceite" }), { target: { value: "Catálogo indexado" } });
  expect(dialog.queryByRole("region", label)).toBeNull();

  fireEvent.input(dialog.getByRole("textbox", { name: "Título" }), { target: { value: "Preparar catálogo mensal" } });
  expect(panel().getByText("Títulos parecidos: Preparar catálogo")).toBeTruthy();
  fireEvent.input(dialog.getByRole("textbox", { name: "Título" }), { target: { value: "Exibir produtos" } });
  expect(dialog.queryByRole("region", label)).toBeNull();

  const dependency = await agent.act({ steps: [
    { ref: "Dependências", action: "setValue", args: [[`Tarefa de trabalho: ${pending.title}`]] },
  ] });
  expect(dependency.ok, dependency.error?.message).toBe(true);
  expect(panel().getByText("Dependências pendentes: Preparar catálogo (Em revisão)")).toBeTruthy();

  const feature = await agent.act({ steps: [{ ref: "Tipo de item", action: "setValue", args: ["Feature"] }] });
  expect(feature.ok, feature.error?.message).toBe(true);
  expect(panel().queryByText(/Dependências pendentes/)).toBeNull();
  expect(panel().getByText("Adicione uma tarefa filha.")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar tarefa" }));
  expect(panel().getByText("Adicione uma tarefa filha.")).toBeTruthy();
  const child = within(dialog.getByRole("group", { name: "Nova tarefa 1" }));
  fireEvent.input(child.getByRole("textbox", { name: "Título" }), { target: { value: "Listar produtos" } });
  expect(dialog.queryByRole("region", label)).toBeNull();
});

test("editar tarefa e feature mostra dependentes, andamento dos filhos e execução do cache no idioma ativo", async () => {
  const feature = item({ id: "feature", title: "Busca", kind: "feature", criteria: ["Acessível"] });
  const index = item({ id: "index", title: "Criar índice", parent_id: feature.id, status: "in_progress",
    criteria: ["Índice disponível"], execution_id: technicalExecution.id });
  const results = item({ id: "results", title: "Mostrar resultados", parent_id: feature.id,
    status: "in_review", dependencies: [index.id] });
  vi.spyOn(api, "plannedWork").mockResolvedValue([feature, index, results]);
  vi.mocked(api.tasks).mockResolvedValue([{
    ...technicalExecution, started_at: technicalExecution.created_at, finished_at: "2026-11-24T00:00:02.500Z",
    cost_usd: 1.25, api_equivalent_usd: 3,
  }]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, costDisplay: "spent" }));
  renderApp();
  const plan = await tree();
  fireEvent.click(await plan.findByText(index.title));
  fireEvent.click(await screen.findByRole("button", { name: "Editar item de trabalho" }));
  const edit = () => screen.findByRole("dialog", { name: "Editar item de trabalho" });
  const dialog = within(await edit());
  const panel = within(dialog.getByRole("region", { name: "Insights do item" }));
  expect(panel.getByText("Tarefas dependentes: Mostrar resultados")).toBeTruthy();
  expect(await panel.findByText(/1 execução · US\$\s*1,25 · 2,5\s*s/)).toBeTruthy();

  try {
    await act(() => i18n.changeLanguage("en"));
    const english = within(await dialog.findByRole("region", { name: "Work item insights" }));
    expect(english.getByText(/1 run · \$1\.25 · 2\.5\s*s/)).toBeTruthy();
  } finally {
    await act(() => i18n.changeLanguage("pt-BR"));
  }

  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Editar item de trabalho" })).toBeNull());
  fireEvent.click(plan.getByText(feature.title));
  fireEvent.click(await (await details(feature.title)).findByRole("button", { name: "Editar item de trabalho" }));
  const featureDialog = within(await edit());
  const featurePanel = within(featureDialog.getByRole("region", { name: "Insights do item" }));
  expect(featurePanel.getByText("Itens filhos: Em andamento (1) e Em revisão (1)")).toBeTruthy();
  expect(featurePanel.getByText(/1 execução · US\$\s*1,25 · 2,5\s*s/)).toBeTruthy();
  expect(featurePanel.queryByText(/Tarefas dependentes/)).toBeNull();
});

const ran = { started_at: "2026-11-24T00:00:00Z", finished_at: "2026-11-24T00:00:02.500Z" };
// Uma página cheia (50) de outras tarefas deixa a lista do app incompleta.
const others = (total: number): Task[] => Array.from({ length: total }, (_, index) => ({ ...technicalExecution, id: `outra-${index}` }));

test.each([
  { name: "parcial com algumas execuções", tasks: [{ ...technicalExecution, ...ran, cost_usd: 1.25 }, ...others(49)], linked: ["sumida"],
    text: /^Pelo menos 1 execução · US\$\s*1,25 · 2,5\s*s · 1 não carregada$/ },
  { name: "parcial sem nenhuma execução", tasks: others(50), linked: ["sumida", "sumida-2"], noOwn: true,
    text: /^Pelo menos 0 execuções · 2 não carregadas$/ },
  { name: "lista completa com execução apagada", tasks: [{ ...technicalExecution, ...ran, cost_usd: 1.25 }], linked: ["apagada"],
    text: /^1 execução · US\$\s*1,25 · 2,5\s*s$/ },
  { name: "custo e duração desconhecidos", tasks: [technicalExecution], linked: [], text: /^1 execução$/ },
  { name: "custo e duração conhecidos só em algumas", tasks: [technicalExecution, { ...technicalExecution, ...ran, id: "outra", cost_usd: 1.25 }],
    linked: ["outra"], text: /^2 execuções · US\$\s*1,25 · 2,5\s*s$/ },
  { name: "~ no modo padrão", tasks: [{ ...technicalExecution, cost_usd: 1.25, api_equivalent_usd: 3 }], linked: [],
    text: /^1 execução · ~US\$\s*4,25$/ },
  { name: "sem ~ no gasto informado", tasks: [{ ...technicalExecution, cost_usd: 1.25, api_equivalent_usd: 3 }], linked: [],
    costDisplay: "spent", text: /^1 execução · US\$\s*1,25$/ },
  { name: "~ no gasto estimado", tasks: [{ ...technicalExecution, cost_usd: 1.25, cost_estimated: true }], linked: [],
    costDisplay: "spent", text: /^1 execução · ~US\$\s*1,25$/ },
] as { name: string; tasks: Task[]; linked: string[]; noOwn?: boolean; costDisplay?: string; text: RegExp }[])(
  "insight de execuções: $name", async ({ tasks, linked, noOwn, costDisplay, text }) => {
    const feature = item({ id: "feature", title: "Busca", kind: "feature", criteria: ["Acessível"] });
    const executions = noOwn ? linked : [technicalExecution.id, ...linked];
    vi.spyOn(api, "plannedWork").mockResolvedValue([feature, ...executions.map((execution_id, index) =>
      item({ id: `t${index}`, title: `Etapa ${index}`, parent_id: feature.id, execution_id }))]);
    vi.mocked(api.tasks).mockImplementation(async (_limit, before) => (before ? [] : tasks));
    if (costDisplay) localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", costDisplay }));
    renderApp();
    fireEvent.click(await (await tree()).findByText(feature.title));
    fireEvent.click(await screen.findByRole("button", { name: "Editar item de trabalho" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Editar item de trabalho" }));
    const panel = within(dialog.getByRole("region", { name: "Insights do item" }));
    expect(await panel.findByText(text)).toBeTruthy();
  },
);

test("cadastra um épico com várias tarefas agrupadas sob features em um único envio", async () => {
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  const create = vi.spyOn(api, "createPlannedWork").mockResolvedValue(item({ id: "epic", kind: "epic", title: "Catálogo" }));
  const submit = vi.spyOn(api, "submit");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Novo item de trabalho" }));
  const editor = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  const filled = await agent.act({ steps: [
    { ref: "Tipo de item", action: "setValue", args: ["Épico"] },
    { ref: "Título", action: "setValue", args: ["Catálogo"] },
  ] });
  expect(filled.ok, filled.error?.message).toBe(true);
  expect(editor.queryByRole("button", { name: "Adicionar tarefa" })).toBeNull();
  fireEvent.click(editor.getByRole("button", { name: "Adicionar feature" }));
  const feature = within(editor.getByRole("group", { name: "Nova feature 1" }));
  fireEvent.input(feature.getByRole("textbox", { name: "Título" }), { target: { value: "Busca" } });
  fireEvent.click(feature.getByRole("button", { name: "Adicionar tarefa" }));
  fireEvent.click(feature.getByRole("button", { name: "Adicionar tarefa" }));
  const first = within(feature.getByRole("group", { name: "Nova tarefa 1" }));
  const second = within(feature.getByRole("group", { name: "Nova tarefa 2" }));
  const save = editor.getByRole("button", { name: "Salvar item de trabalho" });
  expect(save).toHaveProperty("disabled", true);
  fireEvent.input(first.getByRole("textbox", { name: "Título" }), { target: { value: "Indexar produtos" } });
  fireEvent.input(second.getByRole("textbox", { name: "Título" }), { target: { value: "Mostrar resultados" } });
  fireEvent.input(second.getByRole("textbox", { name: "Critérios de aceite" }), { target: { value: "Retorna produtos ativos" } });
  expect(create).not.toHaveBeenCalled();
  expect(submit).not.toHaveBeenCalled();
  fireEvent.click(save);
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create).toHaveBeenCalledWith(project.id, expect.objectContaining({ kind: "epic", title: "Catálogo", children: [
    expect.objectContaining({ kind: "feature", title: "Busca", children: [
      expect.objectContaining({ kind: "task", title: "Indexar produtos" }),
      expect.objectContaining({ kind: "task", title: "Mostrar resultados", criteria: ["Retorna produtos ativos"] }),
    ] }),
  ] }));
});

const sonnet: ModelInfo = {
  id: "sonnet", name: "Sonnet", provider: null, description: null, default: true, efforts: ["low", "high"], default_effort: "low",
};
const opus: ModelInfo = { ...sonnet, id: "opus", name: "Opus", default: false };

async function openPlanningAssistant() {
  fireEvent.click(await screen.findByRole("button", { name: "Novo item de trabalho" }));
  return within(await screen.findByRole("region", { name: "Assistente de planejamento" }));
}

async function sendPlanningMessage(assistant: ReturnType<typeof within>) {
  fireEvent.input(assistant.getByRole("textbox", { name: "Mensagem para o assistente de planejamento" }), {
    target: { value: "Revise o rascunho." },
  });
  const send = assistant.getByRole("button", { name: "Enviar ao assistente" });
  await waitFor(() => expect(send).toHaveProperty("disabled", false));
  fireEvent.click(send);
}

test("o assistente envia o modelo e o esforço escolhidos e exibe a configuração da conversa", async () => {
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  vi.mocked(api.models).mockResolvedValue([sonnet, opus]);
  const submitTask = vi.spyOn(api, "submit").mockImplementation(async (spec) => ({
    ...technicalExecution, ...spec, chat: true,
  }));
  renderApp();
  await screen.findByRole("button", { name: "Novo item de trabalho" });
  expect(api.models).not.toHaveBeenCalled();

  const assistant = await openPlanningAssistant();
  expect((await assistant.findByRole("combobox", { name: "Agent do assistente" })).textContent).toBe("Claude Code");
  // O campo é remontado quando o catálogo chega: confere o placeholder do campo atual.
  await waitFor(() => expect(assistant.getByRole("combobox", { name: "Modelo" }).getAttribute("placeholder"))
    .toBe("Padrão do agent (Sonnet)"));
  fireEvent.click(assistant.getByRole("button", { name: "Mostrar modelos" }));
  fireEvent.click(await screen.findByRole("option", { name: "Opus (opus)" }));
  const effort = await agent.act({ steps: [{ ref: "Esforço", action: "setValue", args: ["high"] }] });
  expect(effort.ok, effort.error?.message).toBe(true);
  expect(assistant.getByRole("combobox", { name: "Esforço" }).textContent).toBe("Alto");

  await sendPlanningMessage(assistant);
  await waitFor(() => expect(submitTask).toHaveBeenCalledWith(expect.objectContaining({
    agent: "claude_code", model: "opus", effort: "high", chat: true,
  })));
  const session = await assistant.findByText("Claude Code · Opus");
  expect(session.closest("header")).toBeTruthy();
  expect(assistant.queryByRole("combobox", { name: "Agent do assistente" })).toBeNull();
  expect(assistant.queryByRole("combobox", { name: "Modelo" })).toBeNull();
  expect(assistant.queryByRole("combobox", { name: "Esforço" })).toBeNull();
});

test("trocar de agent restaura o modelo configurado e envia o esforço padrão", async () => {
  localStorage.setItem("av.settings", JSON.stringify({
    language: "pt-BR", showModelBenchmarks: false,
  }));
  await api.saveRunDefaults({
    agent: "claude_code",
    models: { claude_code: "sonnet", codex: "gpt-padrao" },
    account: null,
  });
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  vi.mocked(api.agents).mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  vi.mocked(api.models).mockImplementation(async (kind) => kind === "codex"
    ? [{ ...sonnet, id: "gpt-padrao", name: "GPT padrão" }]
    : [sonnet, opus]);
  const submitTask = vi.spyOn(api, "submit").mockResolvedValue({
    ...technicalExecution, agent: "codex", model: "gpt-padrao", chat: true,
  });
  renderApp();
  const assistant = await openPlanningAssistant();
  await waitFor(() => expect(assistant.getByRole<HTMLInputElement>("combobox", { name: "Modelo" }).value).toBe("Sonnet"));
  fireEvent.click(assistant.getByRole("button", { name: "Mostrar modelos" }));
  fireEvent.click(await screen.findByRole("option", { name: "Opus (opus)" }));
  const effort = await agent.act({ steps: [{ ref: "Esforço", action: "setValue", args: ["high"] }] });
  expect(effort.ok, effort.error?.message).toBe(true);
  const switched = await agent.act({ steps: [{ ref: "Agent do assistente", action: "setValue", args: ["codex"] }] });
  expect(switched.ok, switched.error?.message).toBe(true);
  await waitFor(() => expect(assistant.getByRole<HTMLInputElement>("combobox", { name: "Modelo" }).value).toBe("GPT padrão"));
  expect(assistant.getByRole("combobox", { name: "Esforço" }).textContent).toBe("Padrão do agent (Baixo)");

  await sendPlanningMessage(assistant);
  await waitFor(() => expect(submitTask).toHaveBeenCalledWith(expect.objectContaining({
    agent: "codex",
  })));
  // O modelo e o esforço que ninguém mexeu ficam com o daemon.
  expect(submitTask.mock.calls[0]![0]).not.toHaveProperty("model");
  expect(submitTask.mock.calls[0]![0]).not.toHaveProperty("effort");
});

test("o assistente não consulta modelos quando não há um agent instalado", async () => {
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  vi.mocked(api.agents).mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: null, available: false },
  ]);
  renderApp();
  const assistant = await openPlanningAssistant();
  expect(await assistant.findByText("Nenhuma CLI de agent está disponível.")).toBeTruthy();
  expect(api.models).not.toHaveBeenCalled();
});

test("a feature recebe tarefas do assistente, mas só salva as que passaram pelo rascunho", async () => {
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  const finished = { ...technicalExecution, chat: true, session_id: "cli-session", model_used: "claude-sonnet" };
  const suggestions = [
    { kind: "task", title: "Indexar produtos", description: "Monte o índice por SKU.", criteria: ["Indexa itens ativos"] },
    { kind: "task", title: "Mostrar resultados" },
  ];
  const submit = vi.spyOn(api, "submit").mockImplementation(async ({ prompt }) => {
    vi.mocked(api.task).mockResolvedValue({ ...finished, prompt });
    vi.mocked(api.events).mockResolvedValue([
      { task_id: finished.id, seq: 1, ts: finished.created_at, type: "user_message", text: prompt },
      { task_id: finished.id, seq: 2, ts: finished.created_at, type: "message",
        text: `Divida a busca em duas tarefas.\n\n\`\`\`planned-work\n${JSON.stringify({ children: suggestions })}\n\`\`\`` },
      { task_id: finished.id, seq: 3, ts: finished.created_at, type: "status", status: "completed" },
    ]);
    return { ...finished, prompt };
  });
  const create = vi.spyOn(api, "createPlannedWork").mockResolvedValue(item({ id: "feature", kind: "feature", title: "Busca" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Novo item de trabalho" }));
  const editor = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  const filled = await agent.act({ steps: [
    { ref: "Tipo de item", action: "setValue", args: ["Feature"] },
    { ref: "Título", action: "setValue", args: ["Busca"] },
  ] });
  expect(filled.ok, filled.error?.message).toBe(true);
  fireEvent.input(editor.getByRole("textbox", { name: "Mensagem para o assistente de planejamento" }), { target: { value: "Divida em tarefas." } });
  const send = editor.getByRole("button", { name: "Enviar ao assistente" });
  await waitFor(() => expect(send).toHaveProperty("disabled", false));
  fireEvent.click(send);
  const apply = await editor.findByRole("button", { name: "Aplicar sugestão: Novos itens filhos" });
  expect(editor.getByText("Claude Code · claude-sonnet")).toBeTruthy();
  expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    prompt: expect.stringContaining('"kind":"feature"'),
  }));
  expect(editor.queryByRole("group", { name: "Nova tarefa 1" })).toBeNull();
  expect(create).not.toHaveBeenCalled();
  fireEvent.click(apply);
  const second = within(editor.getByRole("group", { name: "Nova tarefa 2" }));
  fireEvent.click(second.getByRole("button", { name: "Remover do rascunho: Nova tarefa 2" }));
  expect(create).not.toHaveBeenCalled();
  fireEvent.click(editor.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(project.id, expect.objectContaining({
    kind: "feature", children: [{ ...suggestions[0], children: [] }],
  })));
});

test("a entrega isolada espera o merge antes de liberar o aceite", async () => {
  const delivery = item({ id: "delivery", title: "Entrega isolada", status: "in_review", review_required: true,
    blocked: "pending_merge", execution_id: technicalExecution.id });
  vi.spyOn(api, "plannedWork").mockResolvedValue([delivery]);
  renderApp(`${PLAN}&item=${delivery.id}`);
  const opened = await details(delivery.title);
  expect(opened.getByText(/Aguarde a revisão e a integração/)).toBeTruthy();
  expect(opened.getByRole("button", { name: "Aceitar item de trabalho" })).toHaveProperty("disabled", true);
});

test("a integração que o daemon já fez não pede confirmação", async () => {
  const delivery = item({ id: "delivery", title: "Entrega mesclada", status: "in_review", review_required: true,
    integration_required: true, integrated: true, execution_id: technicalExecution.id });
  vi.spyOn(api, "plannedWork").mockResolvedValue([delivery]);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockResolvedValue({ ...delivery, status: "accepted" });
  renderApp(`${PLAN}&item=${delivery.id}`);
  const opened = await details(delivery.title);
  expect(opened.getByText("Integração antes do aceite: mesclada pelo agent-vision")).toBeTruthy();
  expect(opened.queryByRole("checkbox", { name: "O trabalho foi integrado" })).toBeNull();
  fireEvent.click(opened.getByRole("button", { name: "Aceitar item de trabalho" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, delivery.id, { action: "accept" }));
});

test("separa fim da execução, revisão, integração e aceite que desbloqueia dependência", async () => {
  const delivery = item({ id: "delivery", title: "Entrega da busca", status: "in_review", review_required: true,
    integration_required: true, execution_id: technicalExecution.id, evidence: ["PR 42"] });
  const followup = item({ id: "next", title: "Publicar catálogo", dependencies: [delivery.id], blocked: "dependencies" });
  let items = [delivery, followup];
  vi.spyOn(api, "plannedWork").mockImplementation(async () => items);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockImplementation(async (_project, id, body) => {
    const status = { accept: "accepted", reopen: "open", request_changes: "in_progress" } as const;
    const updated = { ...items.find((candidate) => candidate.id === id)!, status: status[body.action] };
    // O daemon libera a dependente quando a entrega é aceita.
    const next = { ...followup, blocked: body.action === "accept" ? undefined : followup.blocked };
    items = [updated, next];
    return updated;
  });
  renderApp(`${PLAN}&item=${delivery.id}`);
  const plan = await tree();
  const opened = await details(delivery.title);
  const execution = await opened.findByText("Abrir execução");
  expect(execution.closest("a")?.getAttribute("href")).toBe(`/tasks/${technicalExecution.id}`);
  expect(opened.getByText("Concluída")).toBeTruthy();
  expect(opened.getByText("Tarefa de trabalho · Em revisão")).toBeTruthy();
  expect(opened.getByText("PR 42")).toBeTruthy();
  expect(opened.getByRole("button", { name: "Aceitar item de trabalho" })).toHaveProperty("disabled", true);
  expect(transition).not.toHaveBeenCalled();

  fireEvent.click(plan.getByText(followup.title));
  expect(await screen.findByText("Aguardando o aceite das dependências.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Delegar execução" })).toBeNull();
  fireEvent.click((await details(followup.title)).getByRole("button", { name: delivery.title }));
  const pending = within(await screen.findByRole("region", { name: delivery.title }));
  fireEvent.click(pending.getByRole("checkbox", { name: "O trabalho foi integrado" }));
  fireEvent.click(pending.getByRole("button", { name: "Aceitar item de trabalho" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, delivery.id, { action: "accept", integrated: true }));
  expect(await pending.findByText("Tarefa de trabalho · Aceito")).toBeTruthy();

  fireEvent.click(plan.getByText(followup.title));
  expect(await screen.findByRole("button", { name: "Delegar execução" })).toBeTruthy();
  // Aceito, o item sai da árvore; a dependência no detalhe ainda leva a ele.
  fireEvent.click((await details(followup.title)).getByRole("button", { name: delivery.title }));
  fireEvent.click(await screen.findByRole("button", { name: "Reabrir item de trabalho" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, delivery.id, { action: "reopen" }));
  expect(await screen.findByText("A execução precisa declarar a entrega pronta antes do aceite.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Aceitar item de trabalho" })).toBeNull();
});

test("pedir ajustes não aceita a entrega e nova delegação vincula apenas a execução solta a partir do backlog", async () => {
  const work = item({ id: "work", title: "Implementar busca", status: "in_review", execution_id: technicalExecution.id });
  let current = work;
  vi.spyOn(api, "plannedWork").mockImplementation(async () => [current]);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockImplementation(async () => {
    current = { ...work, status: "in_progress" };
    return current;
  });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...technicalExecution, status: "queued" });
  localStorage.setItem("av.delegateDraft", JSON.stringify("Meu rascunho avulso"));
  const message = vi.spyOn(api, "sendMessage");
  const prompt = vi.spyOn(api, "plannedWorkPrompt").mockResolvedValue({ prompt: work.title });
  renderApp(`${PLAN}&item=${work.id}`);
  fireEvent.click(await (await details(work.title)).findByRole("button", { name: "Pedir ajustes" }));
  fireEvent.click(await screen.findByRole("button", { name: "Devolver sem mensagem" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, work.id, { action: "request_changes" }));
  fireEvent.click(await screen.findByRole("button", { name: "Delegar nova execução" }));
  expect(message).not.toHaveBeenCalled();
  expect(prompt).toHaveBeenCalledWith(project.id, work.id, "pt");
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  expect(dialog.getByText(/A execução será atribuída ao item de trabalho/)).toBeTruthy();
  expect(dialog.getByRole("textbox", { name: "Instruções" })).toHaveProperty("value", work.title);
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ cwd: project.path, work_id: work.id, prompt: work.title })));
  expect(localStorage.getItem("av.delegateDraft")).toBe(JSON.stringify("Meu rascunho avulso"));
});

test("aceite em modo manual não publica e a escrita pontual exige confirmação", async () => {
  const work = item({ id: "work", title: "Publicar catálogo" });
  let current = work;
  vi.spyOn(api, "plannedWork").mockImplementation(async () => [current]);
  vi.spyOn(api, "transitionPlannedWork").mockImplementation(async () => {
    current = { ...work, status: "accepted" };
    return current;
  });
  const link = { provider: "github", item: "42", url: null, remote_state: "open", synced_at: null, error: null };
  vi.mocked(api.plannedWorkExternalLink).mockResolvedValue(link);
  vi.mocked(api.plannedWorkPolicies).mockResolvedValue([
    { provider: "github", mode: "manual", direction: "both", authority: "local", states: { accepted: "closed" } },
  ]);
  const sync = vi.spyOn(api, "syncPlannedWorkExternal").mockImplementation(async () => {
    const updated = { ...link, remote_state: "closed" };
    vi.mocked(api.plannedWorkExternalLink).mockResolvedValue(updated);
    return updated;
  });
  renderApp(`${PLAN}&item=${work.id}`);
  expect(await screen.findByText("Política: Manual")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Marcar como feita sem execução" }));
  fireEvent.click(await screen.findByRole("button", { name: "Marcar como feita" }));
  const publish = await screen.findByRole("button", { name: "Publicar estado local" });
  await waitFor(() => expect(publish).toHaveProperty("disabled", false));
  expect(sync).not.toHaveBeenCalled();
  fireEvent.click(publish);
  const prompt = within(await screen.findByRole("alertdialog", { name: "Publicar o estado local?" }));
  expect(prompt.getByText(/GitHub · #42.*closed/)).toBeTruthy();
  fireEvent.click(prompt.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(sync).not.toHaveBeenCalled();
  fireEvent.click(publish);
  fireEvent.click(await screen.findByRole("button", { name: "Confirmar publicação" }));
  await waitFor(() => expect(sync).toHaveBeenCalledWith(project.id, work.id, "outbound"));
  expect(await screen.findByText("Estado remoto: closed")).toBeTruthy();
});

test("tarefa sem execução oferece delegar; marcar como feita fora pede confirmação", async () => {
  const work = item({ id: "work", title: "Implementar busca" });
  let current = work;
  vi.spyOn(api, "plannedWork").mockImplementation(async () => [current]);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockImplementation(async () => {
    current = { ...work, status: "accepted" };
    return current;
  });
  renderApp(`${PLAN}&item=${work.id}`);
  const opened = await details(work.title);
  expect(await opened.findByRole("button", { name: "Delegar execução" })).toBeTruthy();
  expect(opened.queryByRole("button", { name: "Aceitar item de trabalho" })).toBeNull();

  fireEvent.click(opened.getByRole("button", { name: "Marcar como feita sem execução" }));
  const prompt = within(await screen.findByRole("alertdialog", { name: `Marcar “${work.title}” como feita?` }));
  expect(prompt.getByText(/feito fora do agent-vision/)).toBeTruthy();
  fireEvent.click(prompt.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(transition).not.toHaveBeenCalled();

  fireEvent.click(opened.getByRole("button", { name: "Marcar como feita sem execução" }));
  fireEvent.click(await screen.findByRole("button", { name: "Marcar como feita" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, work.id, { action: "accept" }));
});

test("a descrição trazida da fonte aparece em Markdown; sem vínculo, sem carregar imagem", async () => {
  const work = item({ id: "w", title: "Trazida", description: "## Passos\n\n- um\n\n![tela](https://suporte.example/i.png)" });
  vi.spyOn(api, "plannedWork").mockResolvedValue([work]);
  renderApp(`${PLAN}&item=${work.id}`);
  const opened = await details(work.title);
  expect(opened.getByRole("heading", { name: "Passos" })).toBeTruthy();
  expect(opened.getByText("um").closest("ul")).toBeTruthy();
  expect(opened.getByRole("group", { name: "tela" })).toBeTruthy();
  expect(opened.queryByRole("img", { name: "tela" })).toBeNull();
});

test("executar feature abre o Delegar com o preset coordenador e as tarefas no prompt", async () => {
  const feature = item({ id: "feature", title: "Busca nova", kind: "feature", description: "Trocar a busca." });
  const first = item({ id: "first", title: "Índice", parent_id: feature.id, status: "accepted" });
  const second = item({ id: "second", title: "Tela de busca", parent_id: feature.id, dependencies: [first.id] });
  vi.spyOn(api, "plannedWork").mockResolvedValue([feature, first, second]);
  const preset = (id: string, name: string) => ({
    id, name, description: "", agent: "claude_code" as const, model: null, effort: null, autonomy: "full" as const,
    isolated: false, instructions: "", delegates_to: [],
    mcp_servers: [], plugin_tools: [], connections: [], skills: [], created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
  });
  vi.mocked(api.presets).mockResolvedValue([{ ...preset("lead", "Líder"), builtin: "tech_lead" }, preset("coord", "Coordenador")]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...technicalExecution, status: "queued" });
  vi.spyOn(api, "plannedWorkPrompt").mockResolvedValue({ prompt: "Busca nova\n\nTarefas: duas" });
  renderApp(`${PLAN}&item=${feature.id}`);
  const opened = await details(feature.title);
  expect(opened.getByText(/Um agent coordenador delega cada tarefa/)).toBeTruthy();
  expect(opened.queryByRole("button", { name: "Marcar como feita sem execução" })).toBeNull();
  fireEvent.click(await opened.findByRole("button", { name: "Executar feature" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  expect(dialog.getByRole("textbox", { name: "Instruções" })).toHaveProperty("value", "Busca nova\n\nTarefas: duas");
  expect(await dialog.findByText(/Preset Líder: as instruções/)).toBeTruthy();
  // Com o preset já escolhido, a lista mostra todos para dar para trocar.
  fireEvent.focus(dialog.getByRole("combobox", { name: "Preset ou função" }));
  expect(await screen.findByRole("option", { name: "Coordenador" })).toBeTruthy();
  fireEvent.keyDown(dialog.getByRole("combobox", { name: "Preset ou função" }), { key: "Escape" });
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ work_id: feature.id, preset_id: "lead" })));
});

test("salva por provedor os estados autorizados e mantém a política das outras integrações", async () => {
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  vi.mocked(api.projectIntegrations).mockResolvedValue([
    { ...integrationInfoDefaults, provider: "github", label: "org/app", binary: "gh", url: "", available: true },
  ]);
  const otherPolicy: PlannedWorkPolicy = { provider: "outra-fonte", mode: "manual", direction: "both", authority: "local", states: {} };
  vi.mocked(api.plannedWorkPolicies).mockResolvedValue([otherPolicy]);
  const save = vi.spyOn(api, "savePlannedWorkPolicies").mockImplementation(async (_project, policies) => policies);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Políticas de sincronização" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Políticas de sincronização" }));
  await dialog.findByText("Mapeamento de estados");
  const change = await agent.act({ steps: [
    { ref: "Modo de sincronização", action: "setValue", args: ["Automático"] },
    { ref: "Direção da sincronização", action: "setValue", args: ["Local → provedor"] },
    { ref: "Estado remoto para Aceito", action: "setValue", args: ["closed"] },
  ] });
  expect(change.ok, change.error?.message).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar política de sincronização" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(project.id, [
    otherPolicy, { provider: "github", mode: "automatic", direction: "outbound", authority: "local", states: { accepted: "closed" } },
  ]));
});

test("o mapeamento de tipos da política é editável e vai só com as linhas preenchidas", async () => {
  vi.mocked(api.projectIntegrations).mockResolvedValue([
    { ...integrationInfoDefaults, provider: "azure_devops", label: "org/app", binary: "az", url: "", available: true },
  ]);
  vi.mocked(api.plannedWorkPolicies).mockResolvedValue([
    { provider: "azure_devops", mode: "manual", direction: "both", authority: "local", states: {}, import: { Bug: "feature" } },
  ]);
  const save = vi.spyOn(api, "savePlannedWorkPolicies").mockImplementation(async (_project, policies) => policies);
  renderApp("/board?view=plan");
  fireEvent.click(await screen.findByRole("button", { name: "Políticas de sincronização" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Políticas de sincronização" }));
  expect(await dialog.findByRole("combobox", { name: "Projeto" })).toBeTruthy();
  expect(await dialog.findByRole("textbox", { name: "Tipo da fonte 1" })).toHaveProperty("value", "Bug");
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar tipo" }));
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar tipo" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Tipo da fonte 2" }), { target: { value: " User Story " } });
  const level = await agent.act({ steps: [{ ref: "Nível 2", action: "setValue", args: ["Épico"] }] });
  expect(level.ok, level.error?.message).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Remover o tipo Bug" }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar política de sincronização" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(project.id, [expect.objectContaining({ import: { "User Story": "epic" } })]));
});

test("a rota antiga do backlog redireciona para o Plano com o item", async () => {
  vi.mocked(api.plannedWork).mockResolvedValue([item({ id: "work", title: "Implementar busca" })]);
  const router = renderApp(`/projects/${project.id}/backlog?item=work`);
  await details("Implementar busca");
  expect(router.state.location.pathname).toBe(`/board/${project.id}`);
  expect(router.state.location.search).toMatchObject({ view: "plan", item: "work" });
});

test("o Plano mostra soltos, vínculo, dependência e progresso, e a busca mantém os ancestrais", async () => {
  const epic = item({ id: "epic", title: "Plataforma segura", kind: "epic" });
  const feature = item({ id: "feature", title: "Segurança", kind: "feature", parent_id: "epic" });
  const done = item({ id: "done", title: "Trocar chaves", parent_id: "feature", status: "accepted" });
  const base = item({ id: "base", title: "Corrigir IDOR", parent_id: "feature" });
  const next = item({ id: "next", title: "Auditar acessos", parent_id: "feature", dependencies: ["base"], blocked: "dependencies" });
  const loose = item({ id: "loose", title: "Polimento", kind: "feature", blocked: "no_pending_tasks" });
  const alone = item({ id: "alone", title: "Revisar textos" });
  vi.mocked(api.plannedWorkOverview).mockResolvedValue({
    items: [alone, loose, epic, feature, done, base, next], executions: [],
    links: [{ item_id: "base", provider: "azure_devops", item: "187791", url: "https://dev.azure.com/o/p/_workitems/edit/187791" }],
  });
  renderApp("/board?view=plan");
  const plan = await tree();
  await plan.findByRole("button", { name: feature.title });
  expect(plan.getByRole("button", { name: "Abrir #187791 na fonte" })).toBeTruthy();
  expect(plan.getByText("depende de: Corrigir IDOR")).toBeTruthy();
  expect(plan.getAllByText("1/3 aceitas")).toHaveLength(2);
  expect(plan.getAllByText(project.name).length).toBeGreaterThan(0);
  expect(within(plan.getByRole("list", { name: "Features sem épico" })).getByRole("button", { name: loose.title })).toBeTruthy();
  expect(within(plan.getByRole("list", { name: "Tarefas sem feature" })).getByRole("button", { name: alone.title })).toBeTruthy();
  // Dependência pendente não oferece Delegar.
  const row = (title: string) => within(plan.getByRole("button", { name: title }).closest("li")!);
  expect(row(next.title).queryByRole("button", { name: "Delegar" })).toBeNull();
  expect(row(base.title).getByRole("button", { name: "Delegar" })).toBeTruthy();
  expect(row(loose.title).getByRole("button", { name: "Quebrar" })).toBeTruthy();

  expect(plan.queryByRole("button", { name: done.title })).toBeNull();
  fireEvent.click(plan.getByRole("checkbox", { name: "Mostrar aceitos" }));
  expect(await plan.findByRole("button", { name: done.title })).toBeTruthy();

  // Setas entre os títulos; a esquerda fecha o ramo e a preferência fica gravada.
  const featureTitle = plan.getByRole("button", { name: feature.title });
  featureTitle.focus();
  fireEvent.keyDown(featureTitle, { key: "ArrowDown" });
  expect(document.activeElement).toBe(plan.getByRole("button", { name: done.title }));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
  expect(document.activeElement).toBe(featureTitle);
  fireEvent.keyDown(featureTitle, { key: "ArrowLeft" });
  expect(plan.queryByRole("button", { name: base.title })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.boardPlan")!)).toEqual({ collapsed: ["feature"], accepted: true });

  fireEvent.input(screen.getByRole("textbox", { name: "Buscar tarefas" }), { target: { value: "idor" } });
  expect(await plan.findByRole("button", { name: base.title })).toBeTruthy();
  await waitFor(() => expect(plan.queryByRole("button", { name: alone.title })).toBeNull());
  expect(plan.getByRole("button", { name: epic.title })).toBeTruthy();
});

test("+ tarefa cria só com o título, dentro da feature", async () => {
  const feature = item({ id: "feature", title: "Busca", kind: "feature" });
  let items = [feature];
  vi.mocked(api.plannedWork).mockImplementation(async () => items);
  const create = vi.spyOn(api, "createPlannedWork").mockImplementation(async (_project, fields) => {
    const created = item({ id: "nova", title: fields.title, parent_id: "feature" });
    items = [...items, created];
    return created;
  });
  renderApp();
  const plan = await tree();
  fireEvent.click(await plan.findByRole("button", { name: "Adicionar tarefa em Busca" }));
  const field = plan.getByRole("textbox", { name: "Título da nova tarefa em Busca" });
  fireEvent.submit(field.closest("form")!);
  expect(create).not.toHaveBeenCalled();
  fireEvent.input(field, { target: { value: " Criar índice " } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(create).toHaveBeenCalledWith(project.id, { kind: "task", title: "Criar índice", parent_id: "feature" }));
  expect(await plan.findByRole("button", { name: "Criar índice" })).toBeTruthy();
});

test("Quebrar abre o editor da feature com o pedido pronto no assistente", async () => {
  vi.mocked(api.plannedWork).mockResolvedValue([item({ id: "feature", title: "Busca", kind: "feature", blocked: "no_pending_tasks" })]);
  renderApp();
  fireEvent.click(await (await tree()).findByRole("button", { name: "Quebrar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Editar item de trabalho" }));
  expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem para o assistente de planejamento" }).value).toMatch(/^Quebre esta feature/);
});

test("a feature com coordenadora ativa não oferece Executar", async () => {
  vi.mocked(api.task).mockResolvedValue({ ...technicalExecution, status: "running" });
  const feature = item({ id: "feature", title: "Busca", kind: "feature", status: "in_progress", execution_id: technicalExecution.id, blocked: "active" });
  vi.mocked(api.plannedWork).mockResolvedValue([feature, item({ id: "t", title: "Índice", parent_id: "feature" })]);
  renderApp();
  const plan = await tree();
  expect(await plan.findByText("coordenadora")).toBeTruthy();
  expect(plan.queryByRole("button", { name: /Executar/ })).toBeNull();
});

test("aceitar na linha vai direto; com integração ou filho pendente abre o detalhe", async () => {
  const simple = item({ id: "simple", title: "Simples", status: "in_review", execution_id: technicalExecution.id });
  const merge = item({ id: "merge", title: "Com integração", status: "in_review", integration_required: true });
  const feature = item({ id: "feature", title: "Com filhos", kind: "feature", status: "in_review" });
  vi.mocked(api.plannedWork).mockResolvedValue([simple, merge, feature, item({ id: "child", title: "Pendente", parent_id: "feature" })]);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockResolvedValue({ ...simple, status: "accepted" });
  const router = renderApp();
  const plan = await tree();
  const accept = async (title: string) => fireEvent.click(
    within((await plan.findByRole("button", { name: title })).parentElement!).getByRole("button", { name: "Aceitar" }));
  await accept(merge.title);
  await waitFor(() => expect(router.state.location.search).toMatchObject({ item: "merge" }));
  await accept(feature.title);
  await waitFor(() => expect(router.state.location.search).toMatchObject({ item: "feature" }));
  expect(transition).not.toHaveBeenCalled();
  await accept(simple.title);
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, "simple", { action: "accept" }));
});

test("Pedir ajustes devolve e manda a mensagem; a falha depois da devolução fica clara e não repete a transição", async () => {
  const work = item({ id: "work", title: "Implementar busca", status: "in_review", execution_id: technicalExecution.id });
  let current = work;
  vi.mocked(api.plannedWork).mockImplementation(async () => [current]);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockImplementation(async () => (current = { ...work, status: "in_progress" }));
  const message = vi.spyOn(api, "sendMessage").mockRejectedValueOnce(new Error("worktree removida")).mockResolvedValue(technicalExecution);
  renderApp();
  const plan = await tree();
  fireEvent.click(await plan.findByRole("button", { name: "Pedir ajustes" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir ajustes" }));
  const send = dialog.getByRole("button", { name: "Enviar" });
  expect(send).toHaveProperty("disabled", true);
  fireEvent.input(dialog.getByRole("textbox", { name: "O que ajustar" }), { target: { value: " Faltou o teste " } });
  fireEvent.click(send);
  const error = await dialog.findByRole("alert");
  expect(error.textContent).toMatch(/voltou para Em andamento, mas a mensagem não foi enviada: worktree removida/);
  await waitFor(() => expect(plan.queryByText("Esperando você")).toBeNull());
  fireEvent.click(dialog.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Pedir ajustes" })).toBeNull());
  expect(transition).toHaveBeenCalledTimes(1);
  expect(transition).toHaveBeenCalledWith(project.id, "work", { action: "request_changes" });
  expect(message).toHaveBeenLastCalledWith(technicalExecution.id, "Faltou o teste", {});
});

test("Responder manda a mensagem sem transição; sem execução, Pedir ajustes só devolve", async () => {
  const waiting = item({ id: "waiting", title: "Usar IAM", status: "waiting", note: "Qual role vale?", execution_id: technicalExecution.id });
  const feature = item({ id: "feature", title: "Polimento", kind: "feature", status: "in_review" });
  vi.mocked(api.plannedWork).mockResolvedValue([waiting, feature]);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockResolvedValue({ ...feature, status: "in_progress" });
  const message = vi.spyOn(api, "sendMessage").mockResolvedValue(technicalExecution);
  renderApp();
  const plan = await tree();
  fireEvent.click(await plan.findByRole("button", { name: "Responder" }));
  const reply = within(await screen.findByRole("dialog", { name: "Responder" }));
  expect(reply.getByText("Qual role vale?")).toBeTruthy();
  fireEvent.input(reply.getByRole("textbox", { name: "Sua resposta" }), { target: { value: "A de homologação" } });
  fireEvent.click(reply.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(message).toHaveBeenCalledWith(technicalExecution.id, "A de homologação", {}));
  expect(transition).not.toHaveBeenCalled();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  fireEvent.click(plan.getByRole("button", { name: "Pedir ajustes" }));
  fireEvent.click(await screen.findByRole("button", { name: "Devolver sem mensagem" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, "feature", { action: "request_changes" }));
  expect(message).toHaveBeenCalledTimes(1);
});

test("o painel mostra as tentativas e os filhos, e o Esc fecha só com o foco nele", async () => {
  const feature = item({ id: "feature", title: "Busca", kind: "feature", status: "in_progress", execution_id: technicalExecution.id });
  vi.mocked(api.plannedWorkOverview).mockResolvedValue({
    items: [feature, item({ id: "child", title: "Índice", parent_id: "feature" })],
    executions: [{ item_id: "feature", execution_id: "antiga" }, { item_id: "feature", execution_id: technicalExecution.id }],
    links: [],
  });
  vi.mocked(api.task).mockImplementation(async (id) => ({
    ...technicalExecution, id, ...(id === "antiga" ? { agent: "codex", status: "failed", cost_usd: 0.42 } : {}),
  }));
  const router = renderApp(`${PLAN}&item=feature`);
  const opened = await details(feature.title);
  const links = await waitFor(() => {
    const found = opened.getAllByRole("link", { name: "Abrir execução" });
    expect(found).toHaveLength(2);
    return found;
  });
  expect(links.map((link) => link.getAttribute("href"))).toEqual([`/tasks/${technicalExecution.id}`, "/tasks/antiga"]);
  expect(opened.getByText(/US\$\s*0,42/)).toBeTruthy();
  fireEvent.keyDown((await tree()).getByRole("button", { name: feature.title }), { key: "Escape" });
  expect(router.state.location.search).toMatchObject({ item: "feature" });
  fireEvent.click(opened.getByRole("button", { name: "Índice" }));
  await details("Índice");
  const close = screen.getByRole("button", { name: "Fechar detalhe" });
  fireEvent.keyDown(close, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Detalhe do item" })).toBeNull());
  expect(router.state.location.search).not.toHaveProperty("item");
});

test("Sugerir critérios abre o editor com o pedido pronto no assistente e nada é gravado", async () => {
  const bare = item({ id: "bare", title: "Corrigir paginação" });
  vi.mocked(api.plannedWork).mockResolvedValue([bare]);
  const update = vi.spyOn(api, "updatePlannedWork");
  renderApp(`${PLAN}&item=${bare.id}`);
  const opened = await details(bare.title);
  fireEvent.click(await opened.findByRole("button", { name: "Sugerir critérios" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Editar item de trabalho" }));
  expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem para o assistente de planejamento" }).value)
    .toMatch(/^Sugira critérios de aceite/);
  expect(update).not.toHaveBeenCalled();
});

test("o diagnóstico aparece no detalhe, espera a resposta e a opção vai no salvar", async () => {
  const bug = item({
    id: "bug", title: "Busca devolve página vazia", criteria: ["A página 2 traz itens"], status: "waiting",
    diagnose_first: true, diagnosis: "Causa: o deslocamento começa em 1 em `busca.rs:42`.", diagnosis_held: true,
    execution_id: technicalExecution.id,
  });
  vi.mocked(api.plannedWork).mockResolvedValue([bug]);
  const update = vi.spyOn(api, "updatePlannedWork").mockResolvedValue({ ...bug, diagnose_first: false });
  renderApp(`${PLAN}&item=${bug.id}`);
  const opened = await details(bug.title);
  expect(await opened.findByRole("heading", { name: "Diagnóstico" })).toBeTruthy();
  expect(opened.getByText(/o deslocamento começa em 1/)).toBeTruthy();
  expect(opened.getByText("Leia o diagnóstico e responda à execução para liberar o conserto.")).toBeTruthy();
  expect(opened.getByText("Diagnóstico antes do conserto: registrado")).toBeTruthy();
  // Já tem critérios: o atalho de sugerir não aparece.
  expect(opened.queryByRole("button", { name: "Sugerir critérios" })).toBeNull();

  fireEvent.click(opened.getByRole("button", { name: "Editar item de trabalho" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Editar item de trabalho" }));
  const option = dialog.getByRole("checkbox", { name: "Diagnosticar antes de consertar" });
  expect(option.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(option);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(update).toHaveBeenCalledWith(project.id, bug.id, expect.objectContaining({ diagnose_first: false })));
});

test("o detalhe mostra o resultado da suíte que o daemon rodou na entrega", async () => {
  const delivered = item({
    id: "checked", title: "Paginar a busca", status: "in_review", review_required: true, execution_id: technicalExecution.id,
    check: { suite: "cargo", command: "cargo test --locked", ok: true, runs: 2, at: "2026-11-24T12:00:00Z" },
  });
  vi.mocked(api.plannedWork).mockResolvedValue([delivered]);
  renderApp(`${PLAN}&item=${delivered.id}`);
  const opened = await details(delivered.title);
  expect(await opened.findByText(/A suíte do projeto passou \(cargo test --locked\), rodada 2 desta execução/)).toBeTruthy();
});
