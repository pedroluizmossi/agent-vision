import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import official from "@/bindings/providers.json";
import { api, type IntegrationInfo, type PluginInfo, type Project, type Provider, type Task, type WorkItem } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults, workItemDefaults, taskCountsDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const claude = { kind: "claude_code" as const, label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };
const github: IntegrationInfo = { ...integrationInfoDefaults,
  provider: "github",
  label: "dono/app",
  url: "https://github.com/dono/app",
  binary: "gh",
  available: true,
mine: true, };
const issue: WorkItem = { ...workItemDefaults,
  provider: "github",
  id: "12",
  title: "Login quebra",
  kind: null,
  state: "open",
  url: "https://github.com/dono/app/issues/12",
  labels: ["bug"],
  assignees: ["ana"],
  updated_at: "2026-11-20T10:00:00Z",
  column: null,
  body: null,
};

const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "Login quebra",
  cwd: project.path,
  role: "implementador",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: null,
  summary: "Feito.",
  retry_of: null,
  turns: 1,
  source: { provider: "github", id: "12", title: "Login quebra", url: issue.url },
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

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([claude]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([github]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(path = "/") {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

async function openDelegate() {
  renderApp();
  await screen.findByText("conectado");
  fireEvent.click(screen.getByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  return screen.findByRole("dialog", { name: "Delegar tarefa" });
}

test("delega a partir de uma issue: preenche as instruções e envia a origem", async () => {
  const list = vi.spyOn(api, "workItems").mockResolvedValue([issue]);
  const fetchOne = vi.spyOn(api, "workItem").mockResolvedValue({ ...issue, body: "A tela fica branca ao entrar." });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, status: "queued" });
  const dialog = await openDelegate();

  expect(await within(dialog).findByText(/Preenche as instruções a partir de um item aberto em dono\/app/)).toBeTruthy();
  // A lista só é pedida quando o seletor abre.
  expect(list).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("button", { name: "Mostrar itens (Issue do GitHub)" }));
  const option = await screen.findByRole("option", { name: /#12 Login quebra/ });
  expect(list).toHaveBeenCalledWith("p1", "github", "", expect.anything(), {});
  expect(within(option).getByText("open · bug · @ana")).toBeTruthy();
  fireEvent.click(option);

  await waitFor(() => expect(fetchOne).toHaveBeenCalledWith("p1", "github", "12"));
  const instructions = within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  await waitFor(() =>
    expect(instructions.value).toBe(
      "Login quebra\n\nA tela fica branca ao entrar.\n\nOrigem: https://github.com/dono/app/issues/12",
    ),
  );
  expect(within(dialog).getByRole("link", { name: /#12\s*Login quebra/ })).toBeTruthy();

  fireEvent.click(within(dialog).getByRole("button", { name: "Delegar" }));
  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith(
      expect.objectContaining({
        cwd: project.path,
        source: { provider: "github", id: "12", title: "Login quebra", url: issue.url },
      }),
    ),
  );
});

test("desvincular mantém as instruções e a tarefa vai sem origem", async () => {
  vi.spyOn(api, "workItems").mockResolvedValue([issue]);
  vi.spyOn(api, "workItem").mockResolvedValue({ ...issue, body: "corpo" });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, status: "queued", source: null });
  const dialog = await openDelegate();
  fireEvent.input(within(dialog).getByRole("textbox", { name: "Instruções" }), { target: { value: "Corrija isto:" } });
  fireEvent.click(await within(dialog).findByRole("button", { name: "Mostrar itens (Issue do GitHub)" }));
  fireEvent.click(await screen.findByRole("option", { name: /#12 Login quebra/ }));
  const instructions = within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  await waitFor(() => expect(instructions.value).toMatch(/^Corrija isto:\n\nLogin quebra\n\ncorpo/));

  fireEvent.click(within(dialog).getByRole("button", { name: "Desvincular item" }));
  expect(within(dialog).queryByRole("link", { name: /#12/ })).toBeNull();
  expect(instructions.value).toMatch(/^Corrija isto:/);
  fireEvent.click(within(dialog).getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ source: null })));
});

test("sem nenhuma fonte de itens não há seletor", async () => {
  vi.mocked(api.projectIntegrations).mockResolvedValue([]);
  const dialog = await openDelegate();
  await within(dialog).findByRole("textbox", { name: "Instruções" });
  await waitFor(() => expect(api.projectIntegrations).toHaveBeenCalledWith("p1"));
  expect(within(dialog).queryByText("Issue do GitHub")).toBeNull();
});

test("sem a CLI o diálogo explica como liberar", async () => {
  vi.mocked(api.projectIntegrations).mockResolvedValue([
    { ...github, provider: "azure_devops", binary: "az", label: "acme/Proj", available: false },
  ]);
  const dialog = await openDelegate();
  expect(await within(dialog).findByText("Work item do Azure DevOps")).toBeTruthy();
  expect(within(dialog).getByText(/Instale e faça login no `az` para delegar a partir dos itens de acme\/Proj/)).toBeTruthy();
  expect(within(dialog).queryByRole("button", { name: /Mostrar itens/ })).toBeNull();
});

test("a tarefa mostra a issue de origem e abre no navegador", async () => {
  const opened = vi.fn();
  vi.stubGlobal("open", opened);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  renderApp(`/tasks/${task.id}`);
  await screen.findByRole("heading", { name: "#12 · Login quebra" });
  const link = await screen.findByRole("link", { name: /#12\s*Login quebra/ });
  expect(link.closest("div")!.textContent).toContain("Issue do GitHub");
  fireEvent.click(link);
  expect(opened).toHaveBeenCalledWith(issue.url, "_blank", "noopener,noreferrer");
});

const board: IntegrationInfo = { ...integrationInfoDefaults,
  provider: "azure_devops",
  label: "contoso/Projeto Exemplo/EQUIPE",
  url: "https://dev.azure.com/contoso/Projeto%20Exemplo/_boards/board/t/EQUIPE",
  binary: "az",
  available: true,
mine: true, };
const story: WorkItem = { ...workItemDefaults,
  provider: "azure_devops",
  id: "345",
  title: "Story do board",
  kind: "User Story",
  state: "Active",
  column: "Doing",
  url: "https://dev.azure.com/contoso/Projeto%20Exemplo/_workitems/edit/345",
  labels: [],
  assignees: ["Ana"],
  updated_at: null,
  body: null,
};

test("com repositório no GitHub e board no Azure, escolhe de onde puxar o item", async () => {
  vi.mocked(api.projectIntegrations).mockResolvedValue([github, board]);
  const list = vi
    .spyOn(api, "workItems")
    .mockImplementation(async (_project, provider) => (provider === "github" ? [issue] : [story]));
  vi.spyOn(api, "workItem").mockResolvedValue({ ...story, body: "Fazer X" });
  const dialog = await openDelegate();

  const source = await within(dialog).findByRole("radiogroup", { name: "Origem do item" });
  fireEvent.click(within(source).getByRole("radio", { name: "Azure DevOps" }));
  fireEvent.click(await within(dialog).findByRole("button", { name: "Mostrar itens (Work item do Azure DevOps)" }));
  const option = await screen.findByRole("option", { name: /User Story 345 Story do board/ });
  expect(list).toHaveBeenLastCalledWith("p1", "azure_devops", "", expect.anything(), {});
  expect(within(option).getByText("Doing · @Ana")).toBeTruthy();
  fireEvent.click(option);
  const instructions = within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  await waitFor(() => expect(instructions.value).toMatch(/^Story do board\n\nFazer X\n\nOrigem: https:\/\/dev\.azure\.com/));
  expect(api.workItem).toHaveBeenCalledWith("p1", "azure_devops", "345");
});

const plugin = (id: string, name: string, provider: string): PluginInfo => ({
  id, status: "enabled", dir: "", embedded: true, has_settings: true, enabled: true, changes: [], runtime: "not_started",
  manifest: {
    id, name, version: "1.0.0", api: 1, command: ["embutido"], contributes: { events: false, tools: false },
    provides: { provider, label: name, capabilities: ["work_items", "account"] },
    permissions: { network: false, scopes: [], max_autonomy: null },
  },
});

/** Os dois provedores que já vêm com o app, com o `az` fora do PATH. */
async function openProviders() {
  const cli = (binary: string, found: boolean) => ({ binary, env_var: "", login: `${binary} login`, found });
  vi.spyOn(api, "providers").mockResolvedValue(
    (official as Provider[]).map((p) => ({ ...p, cli: p.id === "github" ? cli("gh", true) : cli("az", false) })),
  );
  vi.spyOn(api, "plugins").mockResolvedValue([plugin("github", "GitHub", "github"), plugin("azure-devops", "Azure DevOps", "azure_devops")]);
  vi.spyOn(api, "pluginConfig").mockResolvedValue({
    schema: { fields: [
      { key: "board", label: "Link do board", type: "text", default: "" },
      { key: "assigned_to_me", label: "Só os atribuídos a mim", type: "boolean", default: false },
    ] },
    values: { board: "", assigned_to_me: false },
  });
  renderApp();
  await screen.findByText("conectado");
  fireEvent.click(screen.getByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Extensões" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Provedores" }));
  await dialog.findByRole("region", { name: "Azure DevOps" });
  return dialog;
}

test("cada provedor mostra o que oferece, testa o que está na tela e salva a configuração do plugin", async () => {
  const dialog = await openProviders();
  const github = within(dialog.getByRole("region", { name: "GitHub" }));
  const azure = within(dialog.getByRole("region", { name: "Azure DevOps" }));
  const offered = (card: typeof github, name: string) =>
    within(card.getByRole("list", { name: `O que ${name} oferece` })).getAllByRole("listitem").map((li) => li.textContent);
  expect(offered(github, "GitHub")).toContain("Pull requests e CI");
  expect(offered(azure, "Azure DevOps")).toEqual(["Itens de trabalho", "Pull requests e CI", "Estado do repositório", "Vínculos da conversa", "Teste de conexão"]);
  expect(github.queryByRole("alert")).toBeNull();
  expect(azure.getByRole("alert").textContent).toContain("az login");

  fireEvent.click(azure.getByRole("button", { name: "Configurações", description: "Azure DevOps" }));
  const url = "https://dev.azure.com/contoso/Loja/_boards/board/t/EQUIPE/Stories";
  fireEvent.change(await azure.findByRole("textbox", { name: "Link do board" }), { target: { value: url } });
  const tested = vi.spyOn(api, "testProvider").mockResolvedValue({ account: null, items: 7, note: null });
  fireEvent.click(azure.getByRole("button", { name: "Testar conexão com Azure DevOps" }));
  expect(await azure.findByText("Conectado: 7 work items abertos encontrados")).toBeTruthy();
  expect(tested).toHaveBeenCalledWith("azure_devops", { board: url, assigned_to_me: false });

  const saved = vi.spyOn(api, "savePluginConfig").mockRejectedValueOnce(new Error("valor recusado"));
  fireEvent.click(azure.getByRole("button", { name: "Salvar" }));
  expect((await azure.findByText("valor recusado")).getAttribute("role")).toBe("alert");
  expect(saved).toHaveBeenCalledWith("azure-devops", { board: url, assigned_to_me: false });
});

test("desligar um provedor é um clique, e ligar de novo não pede aprovação", async () => {
  const dialog = await openProviders();
  const github = () => within(dialog.getByRole("region", { name: "GitHub" }));
  const off: PluginInfo = { ...plugin("github", "GitHub", "github"), status: "disabled", enabled: false };
  const disable = vi.spyOn(api, "disablePlugin").mockResolvedValue(off);
  vi.spyOn(api, "plugins").mockResolvedValue([off, plugin("azure-devops", "Azure DevOps", "azure_devops")]);
  vi.spyOn(api, "providers").mockResolvedValue((official as Provider[]).map((p) => ({ ...p, enabled: p.id !== "github" })));
  fireEvent.click(github().getByRole("button", { name: "Desligar" }));
  expect(await github().findByText(/nada é consultado neste serviço/)).toBeTruthy();
  expect(disable).toHaveBeenCalledWith("github");

  const enable = vi.spyOn(api, "enablePlugin").mockResolvedValue(plugin("github", "GitHub", "github"));
  fireEvent.click(await github().findByRole("button", { name: "Ligar" }));
  await waitFor(() => expect(enable).toHaveBeenCalled());
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
});
