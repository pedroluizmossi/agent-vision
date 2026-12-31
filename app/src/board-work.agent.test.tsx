// A visão Trabalho do quadro: colunas, Entrada, faixas e painel da sprint.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { followDisabledIssues } from "@/lib/daemon/cache";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type IntegrationInfo, type PlannedWorkItem, type Project, type Task, type ListedWorkItem } from "@/api";
import { dropAction, inboxEntries, listId, workLanes, type InboxEntry } from "@/components/board/work/model";
import { indexWork } from "@/lib/planned-work";
import { setProjectScope } from "@/lib/workspaces";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskCountsDefaults, taskDefaults, workItemDefaults } from "@/test/fixtures";

const loja: Project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };
const api2: Project = { id: "p2", name: "api", path: "/projetos/api", created_at: "2026-11-24T00:00:00Z" };
const now = new Date().toISOString();
const old = new Date(Date.now() - 15 * 86_400_000).toISOString();

const planned = (id: string, title: string, rest: Partial<PlannedWorkItem> = {}): PlannedWorkItem => ({
  id, title, project_id: "p1", kind: "task", parent_id: null, description: "", criteria: [], dependencies: [],
  review_required: false, integration_required: false, status: "open", execution_id: null,
  note: null, evidence: [], accepted_at: null, revision: 1, ...rest,
});
const items = [
  planned("f1", "Checkout novo", { kind: "feature", status: "in_progress" }),
  planned("f2", "Polimento", { kind: "feature", status: "accepted", accepted_at: now }),
  planned("t1", "Cupom", { parent_id: "f1", dependencies: ["t2"], blocked: "dependencies" }),
  planned("t2", "Frete", { parent_id: "f1", status: "in_progress", execution_id: "exec-1" }),
  planned("t3", "Qual gateway?", { parent_id: "f1", status: "waiting", note: "Escolha o gateway" }),
  planned("t4", "Botão", { parent_id: "f2", status: "accepted", accepted_at: now }),
  planned("t5", "Ícone antigo", { parent_id: "f2", status: "accepted", accepted_at: old }),
  planned("t6", "Solta", { status: "in_review" }),
];
const overview = {
  items,
  executions: [{ execution_id: "exec-0", item_id: "t2" }, { execution_id: "exec-1", item_id: "t2" }],
  links: [{ item_id: "t2", provider: "azure_devops", item: "345", url: "https://dev.azure.com/acme/Loja/_workitems/edit/345" }],
};
const board: IntegrationInfo = {
  ...integrationInfoDefaults, provider: "azure_devops", label: "acme/Loja/Time", url: "https://dev.azure.com/acme/Loja/_boards",
  binary: "az", available: true, mine: true, sprint: true,
};
const work = (id: string, title: string, column: string, kind = "User Story"): ListedWorkItem => ({
  ...workItemDefaults, provider: "azure_devops", id, title, kind, state: "Active", column,
  plan_kind: kind === "Bug" ? "task" : "feature", url: `https://dev.azure.com/acme/Loja/_workitems/edit/${id}`, labels: [], assignees: [], updated_at: null,
});
const execution: Task = {
  ...taskDefaults, id: "exec-1", agent: "codex", prompt: "Frete", cwd: loja.path, autonomy: "full", status: "running",
  created_at: now, started_at: now, finished_at: null, exit_code: null, session_id: null, cost_usd: 1.2, summary: null, retry_of: null, turns: 1,
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(execution);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([loja]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([
    { id: 1, task_id: "exec-1", ts: now, type: "message", text: "Lendo o cálculo do frete" } as never,
  ]);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue(overview);
  vi.spyOn(api, "plannedWork").mockResolvedValue(items);
  vi.spyOn(api, "plannedWorkPolicies").mockResolvedValue([]);
  vi.spyOn(api, "plannedWorkExternalLink").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([board]);
  vi.spyOn(api, "workItemColumns").mockResolvedValue(["Priorizado", "Em Andamento", "Teste"]);
  vi.spyOn(api, "workItems").mockResolvedValue([
    work("345", "Frete", "Em Andamento"),
    work("346", "Pagar com Pix", "Priorizado"),
    work("347", "Erro no total", "Fora do board", "Bug"),
  ]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = "/board?view=work") {
  const client: QueryClient = new QueryClient({ queryCache: followDisabledIssues(() => client), defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  lastClient = client;
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}
let lastClient: QueryClient;
const column = async (name: string) => within(await screen.findByRole("region", { name }));

test("as tarefas ficam pelo estado, com a execução ao vivo dentro do cartão e o resumo em cima", async () => {
  const router = renderApp();
  const progress = await column("Em andamento");
  expect(await progress.findByRole("link", { name: "Frete" })).toBeTruthy();
  expect(progress.getByText("Checkout novo · loja")).toBeTruthy();
  expect(progress.getByText("#345").getAttribute("href")).toContain("/345");
  expect(await progress.findByText("Codex")).toBeTruthy();
  expect(progress.getByText("Rodando")).toBeTruthy();
  expect(await progress.findByText("Lendo o cálculo do frete")).toBeTruthy();
  expect(progress.getByText("+ 1 tentativa")).toBeTruthy();

  const open = await column("Aberto");
  expect(open.getByText("Depende de: Frete")).toBeTruthy();
  const attention = await column("Esperando você");
  expect(attention.getByText("Escolha o gateway")).toBeTruthy();
  expect(attention.getByRole("link", { name: "Solta" })).toBeTruthy();
  const summary = within(await screen.findByRole("navigation", { name: "Resumo do quadro" }));
  expect(await summary.findByRole("button", { name: "2 na entrada" })).toBeTruthy();
  fireEvent.click(summary.getByRole("button", { name: "2 esperando você" }));
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Esperando você");
  expect(summary.getByRole("button", { name: "1 em andamento" })).toBeTruthy();
  // Feature em andamento não vira cartão.
  expect(document.querySelector('[data-work-card="f1"]')).toBeNull();

  fireEvent.click(open.getByRole("link", { name: "Cupom" }));
  await waitFor(() => expect(router.state.location.search).toMatchObject({ view: "work", item: "t1" }));
});

test("a busca da Entrada vai à fonte, fora dos filtros e dos 50 listados, e mostra o que já foi trazido", async () => {
  const list = vi.mocked(api.workItems);
  const listed = await list("p1", "azure_devops", "");
  list.mockImplementation(async (_project, _provider, q) =>
    q === "frete antigo" ? [work("345", "Frete", "Em Andamento"), work("9001", "Frete antigo do legado", "Backlog")]
      : q === "#9002" ? [work("9002", "Achado pelo número", "Backlog")]
        : q === "nada" ? [] : q ? Promise.reject(new Error("az fora do ar")) : listed);
  const router = renderApp();
  const inbox = await column("Entrada");
  await inbox.findByRole("link", { name: "Pagar com Pix" });
  list.mockClear();
  const search = inbox.getByRole("textbox", { name: "Buscar nas fontes de itens" });
  fireEvent.input(search, { target: { value: "f" } });
  fireEvent.input(search, { target: { value: "frete antigo" } });
  expect(await inbox.findByRole("link", { name: "Frete antigo do legado" })).toBeTruthy();
  // Uma letra não vai à fonte; a busca ignora "Atribuídos a mim" e a sprint, que continuam na lista comum.
  expect(list.mock.calls.filter(([, , q]) => q).map(([, , q, , filters]) => [q, filters])).toEqual([["frete antigo", { mine: false, sprint: false }]]);
  expect(inbox.queryByRole("link", { name: "Pagar com Pix" })).toBeNull();
  // As colunas seguem inteiras: a busca da Entrada é só dela.
  expect((await column("Esperando você")).getByRole("link", { name: "Solta" })).toBeTruthy();
  fireEvent.click(inbox.getByRole("button", { name: "Frete" }));
  await waitFor(() => expect(router.state.location.search).toMatchObject({ item: "t2" }));

  fireEvent.input(search, { target: { value: "#9002" } });
  expect(await inbox.findByRole("link", { name: "Achado pelo número" })).toBeTruthy();
  fireEvent.input(search, { target: { value: "nada" } });
  expect(await inbox.findByText("Nenhum item aberto encontrado.")).toBeTruthy();
  fireEvent.input(search, { target: { value: "quebra" } });
  fireEvent.click(await inbox.findByRole("button", { name: "1 fonte com problema" }));
  expect(await screen.findByText(/az fora do ar/)).toBeTruthy();
});

test("a busca do alto também consulta a fonte", async () => {
  const list = vi.mocked(api.workItems);
  renderApp();
  await (await column("Entrada")).findByRole("link", { name: "Pagar com Pix" });
  fireEvent.input(screen.getByRole("textbox", { name: "Buscar tarefas" }), { target: { value: "legado" } });
  await waitFor(() => expect(list.mock.calls.some(([, , q]) => q === "legado")).toBe(true));
});

test("Aceito segue o período, a busca acha pela feature e pelo número, e as colunas recolhem", async () => {
  renderApp();
  const accepted = await column("Aceito");
  await accepted.findByRole("link", { name: "Botão" });
  expect(accepted.queryByRole("link", { name: "Ícone antigo" })).toBeNull();
  fireEvent.click(screen.getByRole("combobox", { name: "Período dos aceitos" }));
  fireEvent.click(await screen.findByRole("option", { name: "Aceitos em 30 dias" }));
  expect(await accepted.findByRole("link", { name: "Ícone antigo" })).toBeTruthy();

  const search = screen.getByRole("textbox", { name: "Buscar tarefas" });
  fireEvent.input(search, { target: { value: "345" } });
  await waitFor(() => expect(document.querySelectorAll("[data-work-card]")).toHaveLength(1));
  fireEvent.input(search, { target: { value: "checkout" } });
  await waitFor(() => expect(document.querySelectorAll("[data-work-card]")).toHaveLength(3));

  fireEvent.click(screen.getByRole("button", { name: "Recolher Aberto" }));
  expect(JSON.parse(localStorage.getItem("av.boardWork")!)).toMatchObject({ collapsed: ["open"], period: "30" });
  expect((await column("Aberto")).queryByRole("link", { name: "Cupom" })).toBeNull();
});

test("a Entrada esconde o que já está vinculado e traz como tarefa ou feature", async () => {
  const success = vi.spyOn(toast, "success");
  const bring = vi.spyOn(api, "importPlannedWork").mockImplementation(async (projectId, body) =>
    planned(`novo-${body.kind}`, "Trazido", { kind: body.kind, project_id: projectId }));
  const router = renderApp();
  const inbox = await column("Entrada");
  expect(await inbox.findByText("Pagar com Pix")).toBeTruthy();
  expect(inbox.queryByText("Frete")).toBeNull();
  expect(inbox.getByRole("button", { name: /^Priorizado/ })).toBeTruthy();

  fireEvent.click(inbox.getByRole("button", { name: "Trazer como tarefa" }));
  await waitFor(() => expect(bring).toHaveBeenCalledWith("p1", { provider: "azure_devops", item: "347", kind: "task" }));
  await waitFor(() => expect(success).toHaveBeenCalledWith("Tarefa “Trazido” trazida"));
  expect(router.state.location.search).toMatchObject({ view: "work" });

  fireEvent.click(await inbox.findByRole("button", { name: "Trazer como feature" }));
  await waitFor(() => expect(router.state.location.search).toMatchObject({ view: "plan", item: "novo-feature" }));
});

test("com o mesmo board em dois projetos, o item aparece uma vez e pergunta o projeto", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([loja, api2]);
  const bring = vi.spyOn(api, "importPlannedWork").mockResolvedValue(planned("novo", "Trazido"));
  renderApp();
  const inbox = await column("Entrada");
  expect(await inbox.findAllByText("Pagar com Pix")).toHaveLength(1);
  fireEvent.click(inbox.getByRole("button", { name: "Trazer como tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Trazer para qual projeto?" }));
  fireEvent.click(dialog.getByRole("button", { name: "api" }));
  await waitFor(() => expect(bring).toHaveBeenCalledWith("p2", { provider: "azure_devops", item: "347", kind: "task" }));
  // Da próxima vez vai direto para o mesmo projeto, e o menu deixa trocar.
  fireEvent.click(await inbox.findByRole("button", { name: "Trazer como feature" }));
  await waitFor(() => expect(bring).toHaveBeenLastCalledWith("p2", { provider: "azure_devops", item: "346", kind: "feature" }));
  // O nome dos projetos não se repete nos cartões: o item é de todos.
  expect(inbox.queryByText("loja, api")).toBeNull();
});

test("uma fonte com erro vira uma linha e não derruba a outra; 50 itens avisam do corte", async () => {
  const github: IntegrationInfo = { ...board, provider: "github", label: "acme/loja", binary: "gh", sprint: false };
  const missing: IntegrationInfo = { ...github, label: "acme/outra", available: false };
  vi.spyOn(api, "projects").mockResolvedValue([loja, api2]);
  vi.spyOn(api, "projectIntegrations").mockImplementation(async (id) => (id === "p1" ? [board, github] : [missing]));
  vi.spyOn(api, "workItems").mockImplementation(async (_project, provider) => {
    if (provider === "azure_devops") throw new Error("login expirado");
    return Array.from({ length: 50 }, (_, i) => ({ ...work(String(i + 1), `Issue ${i + 1}`, "open"), provider: "github", kind: null, url: `https://github.com/acme/loja/issues/${i + 1}` }));
  });
  renderApp();
  const inbox = await column("Entrada");
  expect(await inbox.findByText("Issue 50")).toBeTruthy();
  fireEvent.click(inbox.getByRole("button", { name: "2 fontes com problema" }));
  const problems = within(await screen.findByRole("dialog", { name: "2 fontes com problema" }));
  expect(problems.getByText("Azure DevOps · acme/Loja/Time: login expirado")).toBeTruthy();
  expect(inbox.getByText("GitHub · acme/loja: mostrando os 50 primeiros.")).toBeTruthy();
  expect(problems.getByText(/Instale e faça login no `gh`/)).toBeTruthy();

  fireEvent.click(inbox.getByRole("button", { name: "Atualizar a Entrada" }));
  await waitFor(() => expect(api.workItems).toHaveBeenCalledWith("p1", "github", "", undefined, { mine: true, refresh: true }));
});

test("repositório com issues desligadas sai das fontes, e o painel passa para o Azure DevOps", async () => {
  const github: IntegrationInfo = { ...board, provider: "github", label: "acme/loja", binary: "gh", sprint: false };
  let off = false;
  vi.spyOn(api, "projectIntegrations").mockImplementation(async () => (off ? [board] : [github, board]));
  const list = vi.mocked(api.workItems).getMockImplementation()!;
  vi.spyOn(api, "workItems").mockImplementation(async (project, provider, ...rest) => {
    if (provider !== "github") return list(project, provider, ...rest);
    off = true;
    throw new ApiError("as issues do repositório acme/loja estão desligadas no GitHub", 409, "issues_disabled");
  });
  renderApp("/board/p1?view=work");
  fireEvent.click(await screen.findByRole("button", { name: "Painel da sprint", pressed: false }));
  const panel = await column("Sprint do Azure DevOps");
  expect(await panel.findByText("Pagar com Pix")).toBeTruthy();
  expect(screen.queryByText(/estão desligadas no GitHub/)).toBeNull();
  expect(screen.queryByRole("button", { name: /com problema/ })).toBeNull();
});

test("sem fonte nenhuma, a Entrada convida a configurar", async () => {
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  renderApp();
  const inbox = await column("Entrada");
  expect(await inbox.findByText(/Nenhuma fonte de itens/)).toBeTruthy();
  expect(inbox.getByRole("button", { name: "Abrir integrações" })).toBeTruthy();
});

test("clicar num item da Entrada abre a janela Work items nele", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue({ ...work("346", "Pagar com Pix", "Priorizado"), body: "Desconto à vista." });
  renderApp();
  fireEvent.click(await (await column("Entrada")).findByRole("link", { name: "Pagar com Pix" }));
  const window = within(await screen.findByRole("region", { name: "Work items" }));
  expect(await window.findByText("Desconto à vista.")).toBeTruthy();
});

test("por feature, as faixas dividem um cabeçalho de colunas e a aceita começa recolhida", async () => {
  localStorage.setItem("av.boardWork", JSON.stringify({ grouping: "feature" }));
  renderApp();
  const lane = await column("Checkout novo");
  expect(lane.getByText("0/3 aceitas")).toBeTruthy();
  expect(lane.getByRole("link", { name: "Cupom" })).toBeTruthy();
  expect(screen.getAllByRole("heading", { name: /Esperando você/ })).toHaveLength(1);
  expect((await column("Sem feature")).getByRole("link", { name: "Solta" })).toBeTruthy();

  const done = await column("Polimento");
  expect(done.queryByRole("link", { name: "Botão" })).toBeNull();
  fireEvent.click(done.getByRole("button", { name: "Expandir Polimento" }));
  expect(done.getByRole("link", { name: "Botão" })).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.boardWork")!)).toMatchObject({ lanes: { f2: true } });
});

test("o painel da sprint mostra as colunas da fonte na ordem dela, com as vazias e o item ligado", async () => {
  const router = renderApp("/board/p1?view=work");
  fireEvent.click(await screen.findByRole("button", { name: "Painel da sprint", pressed: false }));
  const panel = await column("Sprint do Azure DevOps");
  await panel.findByText("Pagar com Pix");
  await waitFor(() => expect(panel.getAllByRole("region").map((c) => c.getAttribute("aria-label")))
    .toEqual(["Priorizado", "Em Andamento", "Teste", "Fora do board"]));
  expect(JSON.parse(localStorage.getItem("av.settings")!)).toMatchObject({ boardSprint: true });
  const linked = await panel.findByRole("button", { name: /User Story 345.*Frete.*Rodando/ });
  fireEvent.click(linked);
  await waitFor(() => expect(router.state.location.search).toMatchObject({ item: "t2" }));
  fireEvent.click(panel.getByRole("button", { name: "Fechar o painel da sprint" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Sprint do Azure DevOps" })).toBeNull());
});

test("o painel segue o filtro Sprint atual: desligado, pede e mostra o board inteiro", async () => {
  localStorage.setItem("av.workItems", JSON.stringify({ projectId: "p1", provider: null, mine: true, sprint: false }));
  const list = vi.spyOn(api, "workItems");
  list.mockClear();
  renderApp("/board/p1?view=work");
  fireEvent.click(await screen.findByRole("button", { name: "Painel da sprint", pressed: false }));
  const panel = await column("Board do Azure DevOps");
  await panel.findByText("Pagar com Pix");
  expect(screen.queryByRole("region", { name: "Sprint do Azure DevOps" })).toBeNull();
  expect(list.mock.calls.length).toBeGreaterThan(0);
  expect(list.mock.calls.every(([, , , , filters]) => filters?.sprint === false)).toBe(true);
});

test("só os arrastos que o daemon atende são aceitos", () => {
  const index = indexWork(overview);
  const byId = (id: string) => ({ item: index.byId.get(id) });
  expect(dropAction(byId("t1"), listId("", "open"), listId("", "in_progress"))).toBeNull();
  const free = { item: { ...items[2]!, dependencies: [], blocked: undefined } };
  expect(dropAction(free, listId("", "open"), listId("", "in_progress"))).toBe("delegate");
  expect(dropAction(free, listId("f1", "open"), listId("f2", "in_progress"))).toBeNull();
  expect(dropAction(byId("t3"), listId("", "attention"), listId("", "accepted"))).toBeNull();
  expect(dropAction(byId("t6"), listId("", "attention"), listId("", "accepted"))).toBe("accept");
  expect(dropAction({ item: { ...items[7]!, integration_required: true } }, listId("", "attention"), listId("", "accepted"))).toBe("detail");
  expect(dropAction({ item: { ...items[7]!, integration_required: true, integrated: true } }, listId("", "attention"), listId("", "accepted")))
    .toBe("accept");
  expect(dropAction(byId("t4"), listId("", "accepted"), listId("", "open"))).toBeNull();

  const [entry] = inboxEntries([{ projectIds: ["p2"], provider: "azure_devops", items: [work("346", "Pix", "Novo")] }], index);
  const lanes = workLanes(index, items.filter((item) => item.kind === "task"), "feature", { projects: [loja, api2] });
  const drop = (e: InboxEntry, lane: string | undefined, to: "open" | "in_progress") =>
    dropAction({ entry: e, lane: lanes.find((l) => l.key === lane) }, "inbox", listId(lane ?? "", to));
  expect(drop(entry!, undefined, "open")).toBe("import");
  expect(drop(entry!, undefined, "in_progress")).toBeNull();
  // A feature é de outro projeto; numa do mesmo, o item entra nela, a não ser que já esteja aceita.
  expect(drop(entry!, "f1", "open")).toBeNull();
  expect(drop({ ...entry!, projectIds: ["p1"] }, "f1", "open")).toBe("import");
  expect(drop({ ...entry!, projectIds: ["p1"] }, "f2", "open")).toBeNull();
});

/** A tarefa que já saiu do item 347, antes de ele estar no plano. */
const done = (patch: Partial<Task> = {}): Task => ({
  ...taskDefaults, id: "feita", agent: "claude_code", prompt: "x", cwd: loja.path, autonomy: "full", status: "completed",
  created_at: "2026-11-27T10:00:00Z", turns: 8, related: [],
  source: { provider: "azure_devops", id: "347", title: "Erro no total", url: "https://dev.azure.com/acme/Loja/_workitems/edit/347" },
  ...patch,
} as Task);
const withRuns = (...runs: Task[]) => {
  const tasks = vi.mocked(api.tasks).getMockImplementation();
  vi.mocked(api.tasks).mockImplementation(async (limit, before, filter = {}) => (filter.source ? runs : (await tasks?.(limit, before, filter)) ?? []));
};

test("a Entrada diz o que já foi executado, filtra e liga a execução que já existe", async () => {
  withRuns(done());
  const bring = vi.spyOn(api, "importPlannedWork").mockResolvedValue(planned("novo", "Erro no total", { status: "in_review", execution_id: "feita" }));
  const success = vi.spyOn(toast, "success");
  renderApp();
  const inbox = await column("Entrada");
  expect(await inbox.findByText("1 tarefa · Concluída")).toBeTruthy();
  fireEvent.click(inbox.getByRole("button", { name: "Não executados" }));
  await waitFor(() => expect(inbox.queryByRole("link", { name: "Erro no total" })).toBeNull());
  expect(inbox.getByText("1 item escondido pelos filtros.")).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.boardWork")!)).toMatchObject({ onlyNew: true });
  fireEvent.click(inbox.getByRole("button", { name: "Limpar filtros" }));

  fireEvent.click(await inbox.findByRole("button", { name: "Ligar execução existente" }));
  await waitFor(() => expect(bring).toHaveBeenCalledWith("p1", { provider: "azure_devops", item: "347", kind: "task", adopt: "feita" }));
  await waitFor(() => expect(success).toHaveBeenCalledWith("“Erro no total” trazida, esperando a sua revisão"));
});

test("execução que não serve não é oferecida: rodando, com falha, subtarefa ou já de outro item", async () => {
  withRuns(done({ id: "a", status: "running" }), done({ id: "b", status: "failed" }), done({ id: "c", parent_id: "a" }), done({ id: "exec-1" }), done({ id: "d", cwd: "/fora" }));
  renderApp();
  const inbox = await column("Entrada");
  await inbox.findByText(/tarefas · Rodando/);
  expect(inbox.queryByRole("button", { name: "Ligar execução existente" })).toBeNull();
  expect(inbox.getByRole("button", { name: "Trazer como tarefa" })).toBeTruthy();
});

test("trazer e delegar cria o item e abre o Delegar com ele", async () => {
  const bring = vi.spyOn(api, "importPlannedWork").mockResolvedValue(planned("novo", "Pagar com Pix"));
  vi.spyOn(api, "plannedWorkPrompt").mockResolvedValue({ prompt: "Faça o Pix." });
  renderApp();
  const inbox = await column("Entrada");
  await inbox.findByRole("link", { name: "Pagar com Pix" });
  fireEvent.click(inbox.getByRole("button", { name: "Outras formas de trazer: Pagar com Pix" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Trazer e delegar" }));
  await waitFor(() => expect(bring).toHaveBeenCalledWith("p1", { provider: "azure_devops", item: "346", kind: "task" }));
  const dialog = within(await screen.findByRole("dialog"));
  await waitFor(() => expect((dialog.getByRole("textbox", { name: /Instruções/ }) as HTMLTextAreaElement).value).toContain("Faça o Pix."));
});

test("a Entrada agrupa pela coluna da fonte, recolhe e junta o que está fora do board", async () => {
  renderApp();
  const inbox = await column("Entrada");
  const group = await inbox.findByRole("button", { name: /^Fora do board/ });
  await waitFor(() => expect(group.getAttribute("aria-expanded")).toBe("true"));
  fireEvent.click(group);
  await waitFor(() => expect(inbox.queryByRole("link", { name: "Erro no total" })).toBeNull());
  expect(inbox.getByRole("link", { name: "Pagar com Pix" })).toBeTruthy();
});

test("sem nada a fazer no plano, Aberto explica o que fazer e cria tarefa", async () => {
  // O que já foi aceito não é trabalho a fazer.
  const accepted = planned("ok", "Entregue", { status: "accepted", accepted_at: new Date().toISOString() });
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [accepted], executions: [], links: [] });
  renderApp();
  const open = await column("Aberto");
  expect(await open.findByText(/Nada a fazer no plano/)).toBeTruthy();
  fireEvent.click(open.getByRole("button", { name: "Novo item de trabalho" }));
  expect(await screen.findByRole("dialog")).toBeTruthy();
});

test("o menu do cartão edita o item escolhido e o da Entrada traz para o projeto", async () => {
  const bring = vi.spyOn(api, "importPlannedWork").mockResolvedValue(planned("novo", "Trazido"));
  renderApp();
  const progress = await column("Em andamento");
  fireEvent.contextMenu(await progress.findByRole("link", { name: "Frete" }));
  const edit = await screen.findByRole("menuitem", { name: "Editar item de trabalho" });
  expect(screen.getByRole("menuitem", { name: "Copiar ID" })).toBeTruthy();
  fireEvent.keyDown(edit, { key: "Escape" });
  const inbox = await column("Entrada");
  fireEvent.contextMenu(await inbox.findByText("Pagar com Pix"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Trazer como tarefa" }));
  await waitFor(() => expect(bring).toHaveBeenCalledWith("p1", expect.objectContaining({ kind: "task" })));
});

test("por feature, o resumo leva à faixa que tem o cartão, abrindo-a", async () => {
  localStorage.setItem("av.boardWork", JSON.stringify({ grouping: "feature", lanes: { f1: false } }));
  renderApp();
  const lane = await column("Checkout novo");
  expect(lane.queryByRole("link", { name: "Qual gateway?" })).toBeNull();
  const summary = within(screen.getByRole("navigation", { name: "Resumo do quadro" }));
  fireEvent.click(summary.getAllByRole("button")[0]!);
  expect(lane.getByRole("link", { name: "Qual gateway?" })).toBeTruthy();
  expect(document.activeElement?.contains(lane.getByRole("link", { name: "Qual gateway?" }))).toBe(true);
});

test("atualizar durante uma busca refaz a busca que falhou", async () => {
  const list = vi.mocked(api.workItems);
  const listed = await list("p1", "azure_devops", "");
  let down = true;
  list.mockImplementation(async (_project, _provider, q) => !q ? listed : down ? Promise.reject(new Error("az fora do ar")) : [work("9001", "Frete antigo", "Backlog")]);
  renderApp();
  const inbox = await column("Entrada");
  await inbox.findByRole("link", { name: "Pagar com Pix" });
  fireEvent.input(inbox.getByRole("textbox", { name: "Buscar nas fontes de itens" }), { target: { value: "antigo" } });
  await inbox.findByRole("button", { name: "1 fonte com problema" });
  down = false;
  fireEvent.click(inbox.getByRole("button", { name: "Atualizar a Entrada" }));
  expect(await inbox.findByRole("link", { name: "Frete antigo" })).toBeTruthy();
  expect(inbox.queryByRole("button", { name: "1 fonte com problema" })).toBeNull();
});

test("no Plano, o título da próxima tarefa digitado durante a criação não se perde", async () => {
  let finish = () => {};
  const create = vi.spyOn(api, "createPlannedWork").mockImplementation((_project, input) =>
    new Promise((resolve) => { finish = () => resolve(planned("t9", input.title!, { parent_id: "f1" })); }));
  renderApp("/board/p1?view=plan");
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar tarefa em Checkout novo" }));
  const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Título da nova tarefa em Checkout novo" });
  fireEvent.input(field, { target: { value: "Primeira" } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(create).toHaveBeenCalled());
  fireEvent.input(field, { target: { value: "Segunda" } });
  await act(async () => finish());
  expect(field.value).toBe("Segunda");
});

test("por feature, o recorte da lateral também vale para as faixas", async () => {
  vi.mocked(api.projects).mockResolvedValue([loja, api2]);
  vi.mocked(api.plannedWorkOverview).mockResolvedValue({
    ...overview,
    items: [...items, planned("f9", "Feature da api", { kind: "feature", status: "in_progress", project_id: "p2" })],
  });
  localStorage.setItem("av.boardWork", JSON.stringify({ grouping: "feature" }));
  setProjectScope("project:p1");
  try {
    renderApp();
    expect(await column("Checkout novo")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Feature da api" })).toBeNull();
  } finally {
    setProjectScope("all");
  }
});

test("o painel da sprint continua com as colunas quando uma releitura da fonte falha", async () => {
  renderApp("/board/p1?view=work");
  fireEvent.click(await screen.findByRole("button", { name: "Painel da sprint", pressed: false }));
  const panel = await column("Sprint do Azure DevOps");
  await panel.findByText("Pagar com Pix");
  vi.mocked(api.workItems).mockRejectedValue(new Error("az fora do ar"));
  await act(async () => { await lastClient.invalidateQueries({ queryKey: ["work-items"] }); });
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(panel.getByText("Pagar com Pix")).toBeTruthy();
});
