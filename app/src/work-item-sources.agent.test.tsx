import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type IntegrationInfo, type WorkItem } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, workItemDefaults, taskCountsDefaults } from "@/test/fixtures";

// Uma fonte de plugin (id `jira`) e a mudança de estado de um item, na janela Work Items e no board ao lado
// do quadro. Nenhuma chave de i18n crua pode aparecer para um provedor que o app não conhece.

const project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };
const jira: IntegrationInfo = {
  ...integrationInfoDefaults,
  provider: "jira",
  name: "Jira",
  label: "Jira",
  url: "",
  binary: "",
  available: true,
  mine: false,
};
const github: IntegrationInfo = {
  ...integrationInfoDefaults,
  provider: "github",
  name: "GitHub",
  label: "dono/loja",
  url: "https://github.com/dono/loja",
  binary: "gh",
  available: true,
  mine: true,
};
const item = (id: string, title: string, state: string, extra: Partial<WorkItem> = {}): WorkItem => ({
  ...workItemDefaults,
  provider: "jira",
  id,
  title,
  kind: "Bug",
  state,
  url: `https://jira.example/browse/${id}`,
  labels: [],
  assignees: [],
  updated_at: null,
  column: null,
  ...extra,
});
const bug = item("PROJ-12", "Tela branca no login", "To Do");
const RAW_KEYS = /workItems\.provider\.|workItems\.label\.|itemsBoard\.title\.|sourceComment\.open\./;

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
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
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([github, jira]);
  vi.spyOn(api, "workItems").mockImplementation(async (_p, provider) => (provider === "jira" ? [bug] : []));
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const panel = async () => within(await screen.findByRole("region", { name: "Work items" }));

test("a fonte de um plugin aparece com o nome do daemon, número igual ao id e sem chave crua", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue({ ...bug, body: "Ao entrar, a tela fica branca." });
  renderApp();
  const view = await panel();
  // O seletor de fontes usa o nome traduzido da embutida e o nome do daemon na do plugin.
  const sources = await view.findByRole("radiogroup", { name: "Origem do item" });
  expect(within(sources).getByRole("radio", { name: "GitHub" })).toBeTruthy();
  fireEvent.click(within(sources).getByRole("radio", { name: "Jira" }));
  await waitFor(() => expect(api.workItems).toHaveBeenLastCalledWith("p1", "jira", "", expect.anything(), {}));
  // O plugin não declarou o filtro: o botão não aparece, em vez de não fazer nada.
  expect(view.queryByRole("button", { name: "Atribuídos a mim" })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.workItems")!)).toMatchObject({ provider: "jira" });

  const row = await view.findByRole("button", { name: /^PROJ-12\s*Tela branca no login/ });
  expect(row.textContent).not.toContain("#PROJ-12");
  fireEvent.click(row);
  const detail = within(await view.findByRole("article", { name: "PROJ-12 Tela branca no login" }));
  expect(await detail.findByText("Ao entrar, a tela fica branca.")).toBeTruthy();
  expect(document.body.textContent).not.toMatch(RAW_KEYS);
  // Cor neutra do tema, não a de uma marca.
  expect(view.getByRole("article").closest("[data-brand]")?.getAttribute("data-brand")).toBe("other");
});

test("o painel da sprint do quadro mostra a fonte do plugin sem chave crua", async () => {
  localStorage.setItem("av.workItems", JSON.stringify({ projectId: "p1", provider: "jira", mine: false, sprint: false }));
  localStorage.setItem(
    "av.layout.windows",
    JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: null, bottom: null }, floating: [] }),
  );
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", boardSprint: true }));
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [], executions: [], links: [] });
  renderApp("/board/p1?view=work");
  const board = await screen.findByRole("region", { name: "Itens de Jira" });
  expect(await within(board).findByText("Tela branca no login")).toBeTruthy();
  expect(board.getAttribute("data-brand")).toBe("other");
  expect(document.body.textContent).not.toMatch(RAW_KEYS);
});

test("muda o estado do item, pede confirmação ao fechar e mostra o erro do daemon", async () => {
  localStorage.setItem("av.workItems", JSON.stringify({ projectId: "p1", provider: "jira", mine: true, sprint: true }));
  const failed = vi.spyOn(toast, "error");
  let current = "To Do";
  vi.spyOn(api, "workItem").mockImplementation(async () => ({ ...bug, state: current }));
  const states = vi.spyOn(api, "workItemStates").mockImplementation(async () =>
    ["To Do", "In Progress", "Done"].map((id) => ({ id, label: id, current: id === current })),
  );
  const set = vi.spyOn(api, "setWorkItemState").mockImplementation(async (_p, _prov, _id, state) => {
    current = state;
    return { ok: true };
  });
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: /^PROJ-12\s*Tela branca no login/ }));
  const detail = within(await view.findByRole("article", { name: "PROJ-12 Tela branca no login" }));
  const listed = vi.mocked(api.workItems).mock.calls.length;

  // Um estado que não fecha muda direto.
  fireEvent.click(await detail.findByRole("button", { name: "Mudar o estado (agora: To Do)" }));
  expect(await screen.findByRole("menuitem", { name: /To Do/ })).toHaveProperty("ariaDisabled", "true");
  expect(states).toHaveBeenCalledWith("p1", "jira", "PROJ-12");
  fireEvent.click(screen.getByRole("menuitem", { name: "In Progress" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith("p1", "jira", "PROJ-12", "In Progress"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  // O item e a lista são relidos.
  expect(await detail.findByRole("button", { name: "Mudar o estado (agora: In Progress)" })).toBeTruthy();
  await waitFor(() => expect(vi.mocked(api.workItems).mock.calls.length).toBeGreaterThan(listed));

  // Fechar pede confirmação; cancelar não muda.
  fireEvent.click(detail.getByRole("button", { name: "Mudar o estado (agora: In Progress)" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Done" }));
  let confirm = await screen.findByRole("alertdialog", { name: "Mover o item para Done?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(set).toHaveBeenCalledTimes(1);

  // Confirmado, o daemon recusa: o erro aparece.
  set.mockRejectedValueOnce(new ApiError("plugin jira: transição não permitida", 502, "bad_gateway"));
  fireEvent.click(detail.getByRole("button", { name: "Mudar o estado (agora: In Progress)" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Done" }));
  confirm = await screen.findByRole("alertdialog", { name: "Mover o item para Done?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Mover para Done" }));
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", "jira", "PROJ-12", "Done"));
  await waitFor(() =>
    expect(failed).toHaveBeenCalledWith("Não deu para mudar o estado", { description: "plugin jira: transição não permitida" }),
  );
});
