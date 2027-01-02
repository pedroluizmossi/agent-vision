import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { act } from "@testing-library/react";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type IntegrationInfo, type Task, type WorkItem, type WorkWatchStatus } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults, workItemDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const setPrompt = (value: string) =>
  act(() => agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: [value] }] }));
const project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };
const board: IntegrationInfo = {
  ...integrationInfoDefaults,
  provider: "azure_devops",
  label: "acme/Loja/Time",
  url: "https://dev.azure.com/acme/Loja/_boards",
  binary: "az",
  available: true,
  mine: true, sprint: true,
};
const item = (id: string, title: string, column: string): WorkItem => ({
  ...workItemDefaults,
  provider: "azure_devops",
  id,
  title,
  kind: "User Story",
  state: "Active",
  column,
  url: `https://dev.azure.com/acme/Loja/_workitems/edit/${id}`,
  labels: ["checkout"],
  assignees: ["Ana"],
  updated_at: null,
});
const story = item("345", "Checkout em duas etapas", "Doing");
const other = item("346", "Cupom de desconto", "New");
const linked: Task = {
  ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "Checkout em duas etapas",
  cwd: project.path,
  autonomy: "full",
  status: "running",
  created_at: "2026-11-27T10:00:00Z",
  source: { provider: "azure_devops", id: "345", title: story.title, url: story.url },
} as Task;

beforeEach(() => {
  // O rascunho do Delegar é gravado de novo ao desmontar, depois do `afterEach` do teste anterior.
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem(
    "av.layout.windows",
    JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: "workItems", bottom: null }, floating: [] }),
  );
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter = {}) =>
    filter.source ? [linked] : [],
  );
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([board]);
  vi.spyOn(api, "workItems").mockResolvedValue([story, other]);
  vi.spyOn(api, "workWatch").mockResolvedValue({ interval_secs: 300, boards: [], changes: [], mentions: [] });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const panel = async () => within(await screen.findByRole("region", { name: "Work items" }));

test("lista os itens por coluna, com o selo das tarefas, e pede só os meus da sprint", async () => {
  renderApp();
  const view = await panel();
  const doing = await view.findByRole("region", { name: "Doing" });
  expect(within(doing).getByText("Checkout em duas etapas")).toBeTruthy();
  expect(view.getByRole("region", { name: "New" })).toBeTruthy();
  expect(await within(doing).findByText("1 tarefa · Rodando")).toBeTruthy();
  expect(api.workItems).toHaveBeenCalledWith("p1", "azure_devops", "", expect.anything(), { mine: true, sprint: true });
  expect(api.tasks).toHaveBeenCalledWith(500, undefined, {
    source_home: board.url, source: "azure_devops", source_ids: ["345", "346"], source_related: true,
  });

  fireEvent.click(view.getByRole("button", { name: "Sprint atual" }));
  await waitFor(() =>
    expect(api.workItems).toHaveBeenLastCalledWith("p1", "azure_devops", "", expect.anything(), { mine: true, sprint: false }),
  );
  expect(JSON.parse(localStorage.getItem("av.workItems")!)).toMatchObject({ mine: true, sprint: false });
});

test("o detalhe mostra pai, filhos, comentários e as tarefas, e delega com o item escolhido", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue({
    ...story,
    body: "Pagamento separado do endereço.",
    parent: { id: "10", title: "Checkout novo", kind: "Feature", state: "Active", url: "u" },
    children: [{ id: "401", title: "Ajustar a API", kind: "Task", state: "New", url: "u" }],
    comments: [{ author: "Bia", created_at: "2026-11-20T10:00:00Z", body: "Faltou **o total**" }],
    attachments: [{ name: "erro.txt", size: 2048, url: "https://dev.azure.com/acme/anexo" }],
  });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: /^User Story 345\s*Checkout em duas etapas/ }));

  const detail = within(await view.findByRole("article", { name: "User Story 345 Checkout em duas etapas" }));
  expect(detail.getByText("Pagamento separado do endereço.")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Pai" })).getByText("Checkout novo")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Filhos" })).getByText("Ajustar a API")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Comentários recentes" })).getByText("o total").textContent).toBe("o total");
  // Cada comentário é um cartão próprio, com o autor no nome.
  expect(within(detail.getByRole("article", { name: "Comentário de Bia" })).getByText("Bia")).toBeTruthy();
  const opened = vi.spyOn(window, "open").mockReturnValue(null);
  fireEvent.click(within(detail.getByRole("region", { name: "Anexos" })).getByRole("button", { name: /erro\.txt/ }));
  expect(opened).toHaveBeenCalledWith("https://dev.azure.com/acme/anexo", "_blank", "noopener,noreferrer");
  // Texto num elemento próprio: sem isso o botão fica com a largura de um só de ícone.
  expect(detail.getByRole("button", { name: "Mudar o estado (agora: Active)" }).children).toHaveLength(2);
  expect(await within(detail.getByRole("region", { name: "Tarefas deste item" })).findByRole("link", { name: /Checkout em duas etapas/ })).toBeTruthy();

  fireEvent.click(detail.getByRole("button", { name: "Delegar" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByRole("link", { name: /#345\s*Checkout em duas etapas/ })).toBeTruthy();
  const prompt = dialog.getByRole("textbox", { name: /Instruções/ }) as HTMLTextAreaElement;
  expect(prompt.value).toContain("## Item pai\n\nFeature 10: Checkout novo (Active)");
  expect(prompt.value).toContain("- Task 401: Ajustar a API (New)");
  expect(prompt.value).toContain("Faltou **o total**");

  fireEvent.click(view.getByRole("button", { name: "Voltar para a lista" }));
  expect(await view.findByRole("region", { name: "Doing" })).toBeTruthy();
});

test("projeto sem GitHub nem Azure DevOps aponta para as integrações", async () => {
  vi.mocked(api.projectIntegrations).mockResolvedValue([]);
  renderApp();
  const view = await panel();
  expect(await view.findByText(/Nenhuma fonte de itens vale para loja/)).toBeTruthy();
  expect(view.getByRole("button", { name: "Abrir integrações" })).toBeTruthy();
});

test("delegar outro item troca o texto do anterior, e reabrir o Delegar devolve o vínculo", async () => {
  vi.spyOn(api, "workItem").mockImplementation(async (_project, _provider, id) =>
    id === "345" ? { ...story, body: "Corpo do checkout." } : { ...other, body: "Corpo do cupom." },
  );
  vi.spyOn(api, "presets").mockResolvedValue([]);
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: "Delegar Checkout em duas etapas" }));
  const dialog = within(await screen.findByRole("dialog"));
  const prompt = () => dialog.getByRole("textbox", { name: /Instruções/ }) as HTMLTextAreaElement;
  await waitFor(() => expect(prompt().value).toContain("Corpo do checkout."));
  await setPrompt(`apenas revisa o item abaixo.\n\n${prompt().value}`);
  await waitFor(() => expect(prompt().value.startsWith("apenas revisa")).toBe(true));

  fireEvent.click(view.getByRole("button", { name: "Delegar Cupom de desconto" }));
  await waitFor(() => expect(prompt().value).toContain("Corpo do cupom."));
  expect(prompt().value.startsWith("apenas revisa o item abaixo.\n\nCupom de desconto")).toBe(true);
  expect(prompt().value).not.toContain("Corpo do checkout.");
  expect(await dialog.findByRole("link", { name: /#346\s*Cupom de desconto/ })).toBeTruthy();
  expect(dialog.queryByRole("status", { name: /citam/ })).toBeNull();

  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const reopened = within(await screen.findByRole("dialog"));
  expect(await reopened.findByRole("link", { name: /#346\s*Cupom de desconto/ })).toBeTruthy();

  // Desvincular tira o texto do item; um link de outro item escrito à mão ganha aviso.
  fireEvent.click(reopened.getByRole("button", { name: "Desvincular item" }));
  const field = reopened.getByRole("textbox", { name: /Instruções/ }) as HTMLTextAreaElement;
  await waitFor(() => expect(field.value).toBe("apenas revisa o item abaixo."));
  await setPrompt(`${field.value}\n\nOrigem: ${story.url}`);
  expect(await reopened.findByText("As instruções citam #345, mas nenhum item está vinculado à tarefa.")).toBeTruthy();
});

const second = { id: "p2", name: "api", path: "/projetos/api", created_at: "2026-11-24T00:00:00Z" };
const third = { id: "p3", name: "site", path: "/projetos/site", created_at: "2026-11-24T00:00:00Z" };

async function delegateStory() {
  vi.mocked(api.projects).mockResolvedValue([project, second, third]);
  localStorage.setItem("av.workItems", JSON.stringify({ projectId: "p1" }));
  vi.spyOn(api, "workItem").mockResolvedValue({ ...story, body: "Corpo do checkout." });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  renderApp();
  fireEvent.click(await (await panel()).findByRole("button", { name: "Delegar Checkout em duas etapas" }));
  const dialog = within(await screen.findByRole("dialog"));
  await dialog.findByRole("link", { name: /#345/ });
  return dialog;
}
const changeProject = async (dialog: ReturnType<typeof within>, name: string) => {
  fireEvent.click(dialog.getByRole("combobox", { name: "Projeto" }));
  fireEvent.click(await screen.findByRole("option", { name: new RegExp(`^${name}`) }));
  await waitFor(() => expect(dialog.getByRole("combobox", { name: "Projeto" }).textContent).toContain(name));
};
const CHECKING = "Conferindo se o novo projeto usa a mesma fonte…";
const UNLINKED = "As instruções citam #345, mas nenhum item está vinculado à tarefa.";
const submitButton = (dialog: ReturnType<typeof within>) => dialog.getByRole("button", { name: "Delegar" }) as HTMLButtonElement;
const draft = () => JSON.parse(localStorage.getItem("av.delegateDraftItem") ?? "null");

test("trocar para um projeto com o mesmo board mantém o vínculo, e o envio leva os dois", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(linked);
  let answer!: (sources: IntegrationInfo[]) => void;
  const pending = new Promise<IntegrationInfo[]>((resolve) => { answer = resolve; });
  vi.mocked(api.projectIntegrations).mockImplementation((id) => id === second.id ? pending : Promise.resolve([board]));
  const dialog = await delegateStory();
  await changeProject(dialog, "api");
  expect(await dialog.findByText(CHECKING)).toBeTruthy();
  expect(submitButton(dialog).disabled).toBe(true);

  await act(async () => answer([board]));
  await waitFor(() => expect(dialog.queryByText(CHECKING)).toBeNull());
  expect(dialog.getByRole("link", { name: /#345/ })).toBeTruthy();
  expect(dialog.queryByText(UNLINKED)).toBeNull();
  await waitFor(() => expect(draft()?.projectId).toBe("p2"));
  expect(submitButton(dialog).disabled).toBe(false);
  fireEvent.click(submitButton(dialog));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(
    expect.objectContaining({ cwd: second.path, source: expect.objectContaining({ id: "345" }) }),
  ));
});

test.each([
  ["outro board", async () => [{ ...board, url: "https://dev.azure.com/acme/Outro/_boards" }]],
  ["consulta que falha", async () => { throw new Error("sem resposta"); }],
])("trocar de projeto desfaz o vínculo e avisa: %s", async (_name, answer: () => Promise<IntegrationInfo[]>) => {
  vi.mocked(api.projectIntegrations).mockImplementation((id) => id === second.id ? answer() : Promise.resolve([board]));
  const dialog = await delegateStory();
  await changeProject(dialog, "api");
  expect(await dialog.findByText(UNLINKED)).toBeTruthy();
  expect(dialog.queryByRole("link", { name: /#345/ })).toBeNull();
  await waitFor(() => expect(draft()).toBeNull());
  expect(submitButton(dialog).disabled).toBe(false);
});

test("trocar de novo durante a conferência desfaz o vínculo e descarta a resposta antiga", async () => {
  let answer!: (sources: IntegrationInfo[]) => void;
  const pending = new Promise<IntegrationInfo[]>((resolve) => { answer = resolve; });
  vi.mocked(api.projectIntegrations).mockImplementation((id) => id === second.id ? pending : Promise.resolve([board]));
  const dialog = await delegateStory();
  await changeProject(dialog, "api");
  await dialog.findByText(CHECKING);
  await changeProject(dialog, "site");
  expect(await dialog.findByText(UNLINKED)).toBeTruthy();
  await act(async () => answer([board]));
  expect(dialog.getByText(UNLINKED)).toBeTruthy();
  expect(dialog.queryByText(CHECKING)).toBeNull();
  expect(draft()).toBeNull();
});

test("a resposta de uma conferência antiga não desfaz o vínculo refeito ao reabrir", async () => {
  let answer!: (sources: IntegrationInfo[]) => void;
  const pending = new Promise<IntegrationInfo[]>((resolve) => { answer = resolve; });
  vi.mocked(api.projectIntegrations).mockImplementation((id) => id === second.id ? pending : Promise.resolve([board]));
  const dialog = await delegateStory();
  await changeProject(dialog, "api");
  await dialog.findByText(CHECKING);
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click((await panel()).getByRole("button", { name: "Delegar Checkout em duas etapas" }));
  const reopened = within(await screen.findByRole("dialog"));
  expect(await reopened.findByRole("link", { name: /#345/ })).toBeTruthy();
  await act(async () => answer([]));
  expect(reopened.getByRole("link", { name: /#345/ })).toBeTruthy();
  expect(reopened.queryByText(UNLINKED)).toBeNull();
});

test("o aviso vincula o item citado e acrescenta o link de board como referência", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(linked);
  const dialog = await delegateStory();
  fireEvent.click(dialog.getByRole("button", { name: "Desvincular item" }));
  await setPrompt(`Compare com https://dev.azure.com/acme/Loja/_boards/board/t/T/Stories?workitem=346\n\nOrigem: ${story.url}`);
  vi.mocked(api.workItem).mockImplementation(async (_p, _s, id) => (id === "345" ? story : other));
  fireEvent.click(await dialog.findByRole("button", { name: "Vincular #345" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Adicionar #346 como referência" }));
  expect(await dialog.findByRole("button", { name: "Tirar a referência 346" })).toBeTruthy();
  await waitFor(() => expect(submitButton(dialog).disabled).toBe(false));
  fireEvent.click(submitButton(dialog));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    source: expect.objectContaining({ id: "345" }), related: [expect.objectContaining({ id: "346" })],
  })));
});

test("o que está fora das colunas do board vai para um grupo só, e recolher um grupo é lembrado", async () => {
  vi.spyOn(api, "workItemColumns").mockResolvedValue(["New", "Doing"]);
  vi.mocked(api.workItems).mockResolvedValue([story, other, item("9", "Épico de outro board", "Em andamento")]);
  renderApp();
  const view = await panel();
  const off = within(await view.findByRole("region", { name: "Fora do board" }));
  // O grupo não diz a coluna, então o item diz.
  expect(off.getByText(/Em andamento/)).toBeTruthy();
  expect(view.getAllByRole("region").map((group: HTMLElement) => group.getAttribute("aria-label"))).toEqual(["New", "Doing", "Fora do board"]);

  fireEvent.click(within(view.getByRole("region", { name: "Doing" })).getByRole("button", { name: /^Doing/ }));
  await waitFor(() => expect(view.queryByRole("button", { name: /^User Story 345/ })).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.workItems")!).collapsed).toEqual(["column:Doing"]);
  // A busca abre tudo: um resultado escondido pareceria não existir.
  fireEvent.input(view.getByRole("searchbox", { name: "Buscar work items" }), { target: { value: "checkout" } });
  expect(await view.findByRole("button", { name: /^User Story 345/ })).toBeTruthy();
});

test("o card encurta o título, destaca o bloqueio e só mostra o responsável sem o filtro dos meus", async () => {
  vi.mocked(api.workItems).mockResolvedValue([
    { ...item("1", "[ABC] ABC-1 - [rules] Erro de concorrência", "New"), labels: ["bloqueado-externo", "zendesk"] },
    item("2", "[ABC] Dois", "New"),
    item("3", "[ABC] Três", "New"),
  ]);
  renderApp();
  const view = await panel();
  const row = await view.findByRole("button", { name: /^User Story 1 Erro de concorrência/ });
  expect(row.title).toBe("[ABC] ABC-1 - [rules] Erro de concorrência");
  expect(within(row).getByText(/1 · ABC-1 · rules · zendesk|ABC-1 · rules · zendesk/)).toBeTruthy();
  expect(within(row).getByText("bloqueado-externo").className).toContain("text-failed");
  expect(row.textContent).not.toContain("Ana");
  fireEvent.click(view.getByRole("button", { name: "Atribuídos a mim" }));
  expect((await view.findByRole("button", { name: /^User Story 1 Erro/ })).textContent).toContain("Ana");
});

test("filtra por tipo e agrupa por execução", async () => {
  vi.mocked(api.workItems).mockResolvedValue([story, { ...other, kind: "Bug" }]);
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: "Agrupar por: Coluna" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Execução" }));
  expect(within(await view.findByRole("region", { name: "Rodando" })).getByText("Checkout em duas etapas")).toBeTruthy();
  expect(within(view.getByRole("region", { name: "Sem tarefa" })).getByText("Cupom de desconto")).toBeTruthy();

  fireEvent.click(view.getByRole("button", { name: "Tipo" }));
  fireEvent.click(await screen.findByRole("menuitemcheckbox", { name: "Bug" }));
  await waitFor(() => expect(view.queryByRole("region", { name: "Rodando" })).toBeNull());
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  fireEvent.click(view.getByRole("button", { name: "Limpar filtros" }));
  expect(await view.findByRole("region", { name: "Rodando" })).toBeTruthy();
});

test("as setas andam pelos itens, e fechar o detalhe devolve o foco ao item", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue(story);
  renderApp();
  const view = await panel();
  const first = await view.findByRole("button", { name: /^User Story 346/ });
  const second = view.getByRole("button", { name: /^User Story 345/ });
  first.focus();
  fireEvent.keyDown(first, { key: "ArrowDown" });
  expect(document.activeElement).toBe(second);
  fireEvent.keyDown(second, { key: "Home" });
  expect(document.activeElement).toBe(first);
  fireEvent.click(second);
  fireEvent.click(await view.findByRole("button", { name: "Voltar para a lista" }));
  await waitFor(() => expect(document.activeElement?.getAttribute("data-work-item")).toBe("345"));
});

test("com largura, a lista fica ao lado do item aberto", async () => {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 900, 600));
  vi.spyOn(api, "workItem").mockResolvedValue({ ...story, body: "Corpo." });
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: /^User Story 345/ }));
  expect(await view.findByText("Corpo.")).toBeTruthy();
  expect(view.getByRole("button", { name: /^User Story 345/ }).getAttribute("aria-current")).toBe("true");
  expect(view.getByRole("button", { name: /^User Story 346/ })).toBeTruthy();
  // Busca e filtros ficam sobre a lista, e as ações do item continuam ao alcance do teclado.
  expect(view.getByRole("searchbox", { name: "Buscar work items" })).toBeTruthy();
  expect(view.getByRole("button", { name: "Delegar Cupom de desconto" })).toBeTruthy();
  fireEvent.click(view.getByRole("button", { name: "Fechar o item" }));
  await waitFor(() => expect(view.queryByText("Corpo.")).toBeNull());
});

test("o menu do item muda o estado na origem", async () => {
  vi.spyOn(api, "workItemStates").mockResolvedValue([
    { id: "Active", label: "Active", current: true }, { id: "Test", label: "Test", current: false },
  ]);
  const change = vi.spyOn(api, "setWorkItemState").mockResolvedValue({ ok: true });
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: "Mais ações de Checkout em duas etapas" }));
  expect(api.workItemStates).not.toHaveBeenCalled();
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Estado/ }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Test" }));
  await waitFor(() => expect(change).toHaveBeenCalled());
});

test("o card mostra pai, prioridade, bloqueio oficial, tempo no estado, prazo e comentários", async () => {
  vi.mocked(api.workItems).mockResolvedValue([{
    ...story, labels: [], priority: 1, blocked: true, comment_count: 9,
    updated_at: new Date().toISOString(), state_changed_at: new Date(Date.now() - 12 * 86_400_000).toISOString(),
    due_at: "2020-01-10T15:00:00Z", parent: { id: "10", title: "Sustentação", kind: "Epic", state: "New", url: "u" },
  }]);
  renderApp();
  const row = within(await (await panel()).findByRole("button", { name: /^User Story 345/ }));
  expect(row.getByText(/P1/)).toBeTruthy();
  expect(row.getByText("Bloqueado")).toBeTruthy();
  expect(row.getByText("Sustentação")).toBeTruthy();
  expect(row.getByText("Venceu em 10/01/2020").className).toContain("text-failed");
  expect(row.getByText("9 comentários")).toBeTruthy();
  // A idade é a do estado, e não a da última edição.
  expect(row.getByText(/12/, { selector: "time" }).title).toMatch(/^Neste estado desde .*\nAtualizado em/);
});

test("o detalhe mostra motivo do impedimento, criador, iteração, relacionados e PRs", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue({
    ...story, blocked: true, blocked_reason: "Aguardando outra equipe", sprint: "Time / SP0", created_by: "Carla", priority: 2,
    related: [{ id: "77", title: "Outro caso", kind: "Bug", state: "Active", url: "u" }],
    pulls: [{ number: 52, url: "https://dev.azure.com/acme/p/_git/r/pullrequest/52" }, { number: 14, url: null }],
  });
  const opened = vi.spyOn(window, "open").mockReturnValue(null);
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: /^User Story 345/ }));
  expect(await view.findByText("Bloqueado: Aguardando outra equipe")).toBeTruthy();
  for (const text of ["Time / SP0", "Carla"]) expect(view.getByText(text)).toBeTruthy();
  expect(within(view.getByRole("region", { name: "Itens relacionados" })).getByText("Outro caso")).toBeTruthy();
  // O resumo do topo só lista o que existe, e cada atalho leva o foco à seção.
  const sections = within(view.getByRole("navigation", { name: "Seções do item" }));
  expect(sections.getAllByRole("button").map((button: HTMLElement) => button.textContent)).toEqual([
    "Itens relacionados1", "Pull requests2", "Tarefas deste item1",
  ]);
  fireEvent.click(sections.getByRole("button", { name: /Pull requests/ }));
  expect(document.activeElement).toBe(view.getByRole("region", { name: "Pull requests" }));
  const pulls = within(view.getByRole("region", { name: "Pull requests" }));
  fireEvent.click(pulls.getByRole("button", { name: "PR #52" }));
  expect(opened).toHaveBeenLastCalledWith("https://dev.azure.com/acme/p/_git/r/pullrequest/52", "_blank", "noopener,noreferrer");
  // O do GitHub não tem endereço: abre o item, onde o vínculo está.
  fireEvent.click(pulls.getByRole("button", { name: /PR #14/ }));
  expect(opened).toHaveBeenLastCalledWith(story.url, "_blank", "noopener,noreferrer");
});

test("cada tipo de item tem a sua cor, e um tipo desconhecido fica neutro", async () => {
  const kinds = ["User Story", "Bug", "Epic", "Feature", "Task", "Test Case", "Spike"];
  vi.mocked(api.workItems).mockResolvedValue(kinds.map((kind, i) => ({ ...item(String(i), kind, "New"), kind })));
  renderApp();
  const view = await panel();
  await view.findByRole("button", { name: "Delegar Spike" });
  expect(kinds.map((kind) => view.getAllByTitle(kind).find((el: HTMLElement) => el.classList.contains("text-kind"))?.getAttribute("data-kind") ?? null))
    .toEqual(["story", "bug", "epic", "feature", "task", "test", null]);
});

const run = (patch: Partial<Task>): Task => ({ ...linked, related: [], ...patch }) as Task;

test("as execuções do item vêm de qualquer projeto, sem contar subtarefas e separando quem só o citou", async () => {
  vi.mocked(api.projects).mockResolvedValue([project, second]);
  localStorage.setItem("av.workItems", JSON.stringify({ projectId: "p1" }));
  vi.spyOn(api, "workItem").mockResolvedValue(story);
  const main = run({
    id: "a", status: "completed", cwd: second.path, turns: 8, cost_usd: 1.5, started_at: "2026-11-27T10:00:00Z",
    finished_at: "2026-11-27T10:05:00Z", summary: "## Corrigido o total",
  });
  const tasks = [
    main,
    run({ id: "b", parent_id: "a", status: "completed", turns: 1, cost_usd: null }),
    run({ id: "c", status: "failed", source: { ...linked.source!, id: "999", url: "https://dev.azure.com/acme/Loja/_workitems/edit/999", title: "Outra origem" }, related: [linked.source!] }),
    // O mesmo número noutra organização é outro item.
    run({ id: "d", status: "failed", source: { ...linked.source!, url: "https://dev.azure.com/outra/P/_workitems/edit/345" }, related: [] }),
  ];
  vi.mocked(api.tasks).mockImplementation(async (_limit, _before, filter = {}) => (filter.source ? tasks : []));
  renderApp();
  const view = await panel();
  const row = await view.findByRole("button", { name: /^User Story 345/ });
  expect(await within(row).findByText("1 tarefa · Concluída")).toBeTruthy();
  fireEvent.click(row);
  const section = within(await view.findByRole("region", { name: "Tarefas deste item" }));
  // O custo avisa que falta o de uma delas.
  expect(await section.findByText(/^9 turnos · 1 subtarefa · US\$\s1,50 \(há tarefa sem custo informado\)$/)).toBeTruthy();
  const links = section.getAllByRole("link");
  expect(links).toHaveLength(2);
  expect(links[0].textContent).toMatch(/api · 8 turnos · último turno: 5\s?min 0\s?s · US\$/);
  expect(links[0].textContent).toContain("Corrigido o total");
  expect(section.getByText("Citado por 1 tarefa")).toBeTruthy();
  expect(links[1].textContent).toContain("Outra origem");
});

test("sem resposta do daemon, o item não finge que nunca foi executado", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue(story);
  vi.mocked(api.tasks).mockImplementation(async (_limit, _before, filter = {}) => {
    if (filter.source) throw new Error("fora do ar");
    return [];
  });
  renderApp();
  const view = await panel();
  expect(await view.findByText("Não deu para consultar as tarefas destes itens.")).toBeTruthy();
  fireEvent.click(await view.findByRole("button", { name: /^User Story 345/ }));
  const section = within(await view.findByRole("region", { name: "Tarefas deste item" }));
  expect(await section.findByRole("alert")).toBeTruthy();
  expect(section.queryByText("Nenhuma tarefa saiu deste item ainda.")).toBeNull();
});

test("o item que mudou ganha o ponto de novo, a janela conta e abrir o item apaga o ponto", async () => {
  const watch: WorkWatchStatus = {
    interval_secs: 300,
    boards: [{ provider: "azure_devops", label: "acme/Loja/Time", projects: ["p1"], checked_at: "2026-12-01T10:00:00Z", error: "TF400733: limite" }],
    changes: [{
      provider: "azure_devops", id: "345", title: story.title, url: story.url, kind: "state", from: "New", to: "Active",
      at: "2026-12-01T10:00:00Z", projects: ["p1"], seen: false,
    }],
    mentions: [],
  };
  vi.spyOn(api, "workWatch").mockResolvedValue(watch);
  const seen = vi.spyOn(api, "markWorkItemSeen").mockResolvedValue(undefined);
  vi.spyOn(api, "workItem").mockResolvedValue(story);
  renderApp();
  const view = await panel();
  const row = await view.findByRole("button", { name: /^Mudou\s*User Story 345/ });
  expect(view.getByRole("button", { name: /^User Story 346/ })).toBeTruthy();
  expect(view.getByText("1 mudou")).toBeTruthy();
  expect(view.getByText(/^Atualizado/)).toBeTruthy();
  expect(view.getByText("A última leitura em segundo plano falhou: TF400733: limite")).toBeTruthy();
  expect(await screen.findByRole("button", { name: /^Work items: 1 mudou/ })).toBeTruthy();

  fireEvent.click(row);
  await view.findByRole("article", { name: "User Story 345 Checkout em duas etapas" });
  await waitFor(() => expect(seen).toHaveBeenCalledWith("azure_devops", "345", story.url));
  expect(view.queryByText("1 mudou")).toBeNull();
});

test("as menções aparecem na janela Atividade e abrem o item nos Work items", async () => {
  localStorage.setItem(
    "av.layout.windows",
    JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: "activity", bottom: null }, floating: [] }),
  );
  vi.spyOn(api, "workWatch").mockResolvedValue({
    interval_secs: 300,
    boards: [],
    changes: [{
      provider: "azure_devops", id: "346", title: other.title, url: other.url, kind: "mentioned", from: null, to: null,
      at: "2026-12-01T10:00:00Z", projects: ["p1"], seen: false,
    }],
    mentions: [{
      provider: "azure_devops", id: "346", title: other.title, url: other.url, kind: "User Story", state: "New",
      updated_at: "2026-12-01T09:00:00Z", projects: ["p1"],
    }],
  });
  vi.spyOn(api, "workItem").mockResolvedValue(other);
  vi.spyOn(api, "markWorkItemSeen").mockResolvedValue(undefined);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  renderApp();
  const activity = within(await screen.findByRole("region", { name: "Atividade" }));
  const mentions = within(await activity.findByRole("region", { name: /Menções/ }));
  const mention = mentions.getByRole("button", { name: /Mudou\s*#346 Cupom de desconto/ });
  // O ícone e a cor são os do tipo do item, como na janela Work items.
  expect(mention.querySelector('[data-kind="story"]')?.getAttribute("title")).toBe("User Story");
  fireEvent.click(mention);
  expect(await (await panel()).findByRole("article", { name: "User Story 346 Cupom de desconto" })).toBeTruthy();
});

test("menções de mesmo número em organizações diferentes são linhas separadas, cada uma com o próprio ponto", async () => {
  localStorage.setItem(
    "av.layout.windows",
    JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: "activity", bottom: null }, floating: [] }),
  );
  const url = (org: string) => `https://dev.azure.com/${org}/Loja/_workitems/edit/7`;
  const mention = (org: string, title: string) => ({
    provider: "azure_devops", id: "7", title, url: url(org), kind: "User Story", state: "New", updated_at: null, projects: ["p1"],
  });
  const change = (org: string, title: string, seen: boolean) => ({
    provider: "azure_devops", id: "7", title, url: url(org), kind: "mentioned" as const, from: null, to: null,
    at: "2026-12-01T10:00:00Z", projects: ["p1"], seen,
  });
  vi.spyOn(api, "workWatch").mockResolvedValue({
    interval_secs: 300,
    boards: [],
    changes: [change("orgA", "Já vista", true), change("orgB", "Ainda nova", false)],
    mentions: [mention("orgA", "Já vista"), mention("orgB", "Ainda nova")],
  });
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  const errors = vi.spyOn(console, "error").mockImplementation(() => {});
  renderApp();
  const activity = within(await screen.findByRole("region", { name: "Atividade" }));
  const mentions = within(await activity.findByRole("region", { name: /Menções/ }));
  expect(errors.mock.calls.filter(([message]) => String(message).includes("same key"))).toEqual([]);
  expect(mentions.getByRole("button", { name: /Ainda nova/ }).querySelector("[data-fresh]")).toBeTruthy();
  expect(mentions.getByRole("button", { name: /Já vista/ }).querySelector("[data-fresh]")).toBeNull();
});

test("o menu do work item oferece trazer e delegar sem importar ao abrir", async () => {
  const bring = vi.spyOn(api, "importPlannedWork");
  renderApp();
  const view = await panel();
  fireEvent.contextMenu(await view.findByText("Checkout em duas etapas"));
  expect(await screen.findByRole("menuitem", { name: "Trazer como tarefa" })).toBeTruthy();
  expect(screen.getByRole("menuitem", { name: "Copiar ID" })).toBeTruthy();
  expect(screen.getByRole("menuitem", { name: "Copiar URL" })).toBeTruthy();
  expect(bring).not.toHaveBeenCalled();
});

test("a janela que segue a tela não leva o item aberto nem os filtros para outro projeto", async () => {
  const site = { ...project, id: "p2", name: "site", path: "/projetos/site" };
  vi.mocked(api.projects).mockResolvedValue([project, site]);
  vi.mocked(api.workItems).mockImplementation(async (id) => (id === "p1" ? [story, { ...other, kind: "Bug" }] : [item("345", "Página inicial", "Doing")]));
  const read = vi.spyOn(api, "workItem").mockImplementation(async (id) => (id === "p1" ? { ...other, kind: "Bug" } : story));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const view = await panel();
  await view.findByText("Checkout em duas etapas");
  fireEvent.click(view.getByRole("button", { name: "Tipo" }));
  fireEvent.click(await screen.findByRole("menuitemcheckbox", { name: "Bug" }));
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(view.queryByText("Checkout em duas etapas")).toBeNull());
  fireEvent.click(view.getByRole("button", { name: /^Bug 346/ }));
  await view.findByRole("article", { name: "Bug 346 Cupom de desconto" });

  await act(() => router.navigate({ to: "/projects/$projectId", params: { projectId: "p2" } }));
  expect(await view.findByText("Página inicial")).toBeTruthy();
  expect(view.queryByRole("article")).toBeNull();
  expect(read).not.toHaveBeenCalledWith("p2", expect.anything(), expect.anything());
});

test("Só o que mudou deixa na lista os itens com mudança ainda não vista", async () => {
  vi.mocked(api.workWatch).mockResolvedValue({
    interval_secs: 300, boards: [], mentions: [],
    changes: [{
      provider: "azure_devops", id: "345", title: story.title, url: story.url, kind: "state", from: "New", to: "Active",
      at: "2026-12-01T10:00:00Z", projects: ["p1"], seen: false,
    }],
  });
  renderApp();
  const view = await panel();
  await view.findByText("Cupom de desconto");
  fireEvent.click(await view.findByRole("button", { name: "Só o que mudou" }));
  await waitFor(() => expect(view.queryByText("Cupom de desconto")).toBeNull());
  expect(view.getByText("Checkout em duas etapas")).toBeTruthy();
  fireEvent.click(view.getByRole("button", { name: "Limpar filtros" }));
  expect(await view.findByText("Cupom de desconto")).toBeTruthy();
});

test("a menção de uma fonte sem número mostra o id como ela escreve", async () => {
  localStorage.setItem(
    "av.layout.windows",
    JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: "activity", bottom: null }, floating: [] }),
  );
  vi.mocked(api.workWatch).mockResolvedValue({
    interval_secs: 300, boards: [], changes: [],
    mentions: [{ provider: "jira", id: "PROJ-12", title: "Cupom", url: "https://jira.acme/PROJ-12", kind: null, state: null, updated_at: null, projects: [] }],
  });
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  renderApp();
  const activity = within(await screen.findByRole("region", { name: "Atividade" }));
  expect((await activity.findByRole("button", { name: /PROJ-12/ })).textContent).toBe("PROJ-12 Cupom");
});
