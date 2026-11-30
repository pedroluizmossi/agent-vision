import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type IntegrationInfo, type IntegrationSettings, type Project, type Task, type WorkItem } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults, workItemDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const claude = { kind: "claude_code" as const, label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };
const github: IntegrationInfo = { ...integrationInfoDefaults,
  provider: "github",
  label: "dono/app",
  url: "https://github.com/dono/app",
  binary: "gh",
  available: true,
};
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
  autonomy: "edit",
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
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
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
  await screen.findByRole("heading", { name: "Login quebra" });
  const link = screen.getByRole("link", { name: /#12\s*Login quebra/ });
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
};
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

const defaults: IntegrationSettings = {
  github: { enabled: true, assigned_to_me: false },
  azure_devops: {
    enabled: true,
    organization: "",
    project: "",
    team: "",
    backlog: "all",
    assigned_to_me: false,
    current_sprint: false,
  },
};

async function openIntegrationsSettings() {
  vi.spyOn(api, "integrationSettings").mockResolvedValue({
    settings: defaults,
    clis: [
      { provider: "github", binary: "gh", path: "/usr/bin/gh" },
      { provider: "azure_devops", binary: "az", path: "/usr/bin/az" },
    ],
  });
  renderApp();
  await screen.findByText("conectado");
  fireEvent.click(screen.getByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Integrações" }));
  await dialog.findByRole("region", { name: "Azure DevOps" });
  return dialog;
}

test("a URL do board preenche o Azure DevOps nas configurações e o Salvar do painel grava no daemon", async () => {
  const dialog = await openIntegrationsSettings();
  const azure = within(dialog.getByRole("region", { name: "Azure DevOps" }));
  fireEvent.input(azure.getByRole("textbox", { name: "URL do board" }), {
    target: { value: "https://dev.azure.com/contoso/Projeto%20Exemplo/_boards/board/t/EQUIPE/Stories" },
  });
  expect(azure.getByRole<HTMLInputElement>("textbox", { name: "Organização" }).value).toBe("https://dev.azure.com/contoso");
  expect(azure.getByRole<HTMLInputElement>("textbox", { name: "Projeto" }).value).toBe("Projeto Exemplo");
  expect(azure.getByRole<HTMLInputElement>("textbox", { name: "Time" }).value).toBe("EQUIPE");
  fireEvent.click(azure.getByRole("switch", { name: "Só a sprint atual" }));

  const tested = vi.spyOn(api, "testIntegration").mockResolvedValue({ account: null, items: 7 });
  fireEvent.click(azure.getByRole("button", { name: "Testar conexão com Azure DevOps" }));
  expect(await azure.findByText("Conectado: 7 work items abertos encontrados")).toBeTruthy();
  expect(tested).toHaveBeenCalledWith("azure_devops", expect.objectContaining({
    azure_devops: expect.objectContaining({ team: "EQUIPE", backlog: "requirements", current_sprint: true }),
  }));

  const github = within(dialog.getByRole("region", { name: "GitHub" }));
  fireEvent.click(github.getByRole("switch", { name: "Só atribuídos a mim" }));

  const saved = vi.spyOn(api, "saveIntegrationSettings").mockImplementation(async (s) => s);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar integrações" }));
  await waitFor(() =>
    expect(saved).toHaveBeenCalledWith({
      github: { enabled: true, assigned_to_me: true },
      azure_devops: {
        enabled: true,
        organization: "https://dev.azure.com/contoso",
        project: "Projeto Exemplo",
        team: "EQUIPE",
        backlog: "requirements",
        assigned_to_me: false,
        current_sprint: true,
      },
    }),
  );
  // O painel grava no daemon e continua aberto, sem mudanças pendentes.
  expect(await dialog.findByText("Integrações salvas.")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Salvar integrações" }) as HTMLButtonElement).disabled).toBe(true);
});

test("erro ao salvar as integrações mantém o diálogo aberto com a mensagem", async () => {
  const dialog = await openIntegrationsSettings();
  const github = within(dialog.getByRole("region", { name: "GitHub" }));
  fireEvent.click(github.getByRole("switch", { name: "Usar o GitHub" }));
  vi.spyOn(api, "saveIntegrationSettings").mockRejectedValue(new Error("informe o projeto do Azure DevOps"));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar integrações" }));
  expect(await dialog.findByText(/Não foi possível salvar as integrações.*informe o projeto/)).toBeTruthy();
  expect(screen.getByRole("dialog", { name: "Configurações" })).toBeTruthy();
});
