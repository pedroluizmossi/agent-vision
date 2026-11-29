import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { act } from "@testing-library/react";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type IntegrationInfo, type Task, type WorkItem } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults, workItemDefaults } from "@/test/fixtures";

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
  sprint: true,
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
  autonomy: "edit",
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
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([board]);
  vi.spyOn(api, "workItems").mockResolvedValue([story, other]);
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
  expect(await within(doing).findByRole("img", { name: "1 tarefa, a última: Rodando" })).toBeTruthy();
  expect(api.workItems).toHaveBeenCalledWith("p1", "azure_devops", "", expect.anything(), { mine: true, sprint: true });
  expect(api.tasks).toHaveBeenCalledWith(500, undefined, { project: "p1", source: "azure_devops", source_ids: ["345", "346"] });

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
    comments: [{ author: "Bia", created_at: "2026-11-20T10:00:00Z", body: "Faltou o total" }],
  });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  renderApp();
  const view = await panel();
  fireEvent.click(await view.findByRole("button", { name: /^User Story 345\s*Checkout em duas etapas/ }));

  const detail = within(await view.findByRole("article", { name: "User Story 345 Checkout em duas etapas" }));
  expect(detail.getByText("Pagamento separado do endereço.")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Pai" })).getByText("Checkout novo")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Filhos" })).getByText("Ajustar a API")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Comentários recentes" })).getByText("Faltou o total")).toBeTruthy();
  expect(within(detail.getByRole("region", { name: "Tarefas deste item" })).getByRole("link", { name: "Checkout em duas etapas" })).toBeTruthy();

  fireEvent.click(detail.getByRole("button", { name: "Delegar" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByRole("link", { name: /#345\s*Checkout em duas etapas/ })).toBeTruthy();
  const prompt = dialog.getByRole("textbox", { name: /Instruções/ }) as HTMLTextAreaElement;
  expect(prompt.value).toContain("## Item pai\n\nFeature 10: Checkout novo (Active)");
  expect(prompt.value).toContain("- Task 401: Ajustar a API (New)");
  expect(prompt.value).toContain("Faltou o total");

  fireEvent.click(view.getByRole("button", { name: "Voltar para a lista" }));
  expect(await view.findByRole("region", { name: "Doing" })).toBeTruthy();
});

test("projeto sem GitHub nem Azure DevOps aponta para as integrações", async () => {
  vi.mocked(api.projectIntegrations).mockResolvedValue([]);
  renderApp();
  const view = await panel();
  expect(await view.findByText(/loja não tem remote do GitHub nem board do Azure DevOps/)).toBeTruthy();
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
