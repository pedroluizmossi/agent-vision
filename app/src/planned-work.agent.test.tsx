import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type PlannedWorkItem, type PlannedWorkPolicy, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const project: Project = { id: "p1", name: "Meu app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" };
const technicalExecution: Task = {
  ...taskDefaults,
  id: "00000000-2222-3333-4444-555555555555",
  agent: "claude_code", prompt: "Implementar busca", cwd: project.path, autonomy: "edit", status: "completed",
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
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "claude_code" }));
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
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "plannedWorkExternalLink").mockResolvedValue(null);
  vi.spyOn(api, "plannedWorkPolicies").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = `/projects/${project.id}/backlog`) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("Novo trabalho oferece criação sem executar agent e leva ao backlog do projeto escolhido", async () => {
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
  await waitFor(() => expect(router.state.location.pathname).toBe(`/projects/${other.id}/backlog`));
  expect(create).toHaveBeenCalledWith(other.id, expect.objectContaining({ kind: "epic", title: created.title }));
  expect(delegate).not.toHaveBeenCalled();
  expect(await screen.findByRole("treeitem", { name: /Melhorar busca/ })).toBeTruthy();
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
  const tree = await screen.findByRole("tree", { name: "Hierarquia do trabalho" });
  const featureRow = within(tree).getByRole("treeitem", { name: /Busca do catálogo/ });
  expect(within(tree).getByRole("treeitem", { name: /Experiência de busca/ }).contains(featureRow)).toBe(true);

  fireEvent.click(screen.getByRole("button", { name: "Novo item de trabalho" }));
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
  const created = await within(tree).findByRole("treeitem", { name: /Implementar busca/ });
  expect(featureRow.contains(created)).toBe(true);
  expect(created.getAttribute("aria-selected")).toBe("true");

  fireEvent.click(screen.getByRole("button", { name: "Editar item de trabalho" }));
  const editDialog = within(await screen.findByRole("dialog", { name: "Editar item de trabalho" }));
  const move = await agent.act({ steps: [{ ref: "Item pai", action: "setValue", args: ["Sem item pai"] }] });
  expect(move.ok, move.error?.message).toBe(true);
  fireEvent.click(editDialog.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(edit).toHaveBeenCalledWith(project.id, "new", expect.objectContaining({ parent_id: null })));
  expect(edit.mock.calls[0]?.[2]).not.toHaveProperty("kind");
  await waitFor(() => expect(featureRow.contains(within(tree).getByRole("treeitem", { name: /Implementar busca/ }))).toBe(false));
});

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

test("a feature recebe tarefas do assistente, mas só salva as que passaram pelo rascunho", async () => {
  vi.spyOn(api, "plannedWork").mockResolvedValue([]);
  const finished = { ...technicalExecution, chat: true, session_id: "cli-session" };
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
  expect(submit).toHaveBeenCalledWith(expect.objectContaining({ prompt: expect.stringContaining('"kind":"feature"') }));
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

test("separa fim da execução, revisão, integração e aceite que desbloqueia dependência", async () => {
  const delivery = item({ id: "delivery", title: "Entrega da busca", status: "in_review", review_required: true,
    integration_required: true, execution_id: technicalExecution.id, evidence: ["PR 42"] });
  const followup = item({ id: "next", title: "Publicar catálogo", dependencies: [delivery.id] });
  let items = [delivery, followup];
  vi.spyOn(api, "plannedWork").mockImplementation(async () => items);
  const transition = vi.spyOn(api, "transitionPlannedWork").mockImplementation(async (_project, id, body) => {
    const status = { accept: "accepted", reopen: "open", request_changes: "in_progress" } as const;
    const updated = { ...items.find((candidate) => candidate.id === id)!, status: status[body.action] };
    items = items.map((candidate) => candidate.id === id ? updated : candidate);
    return updated;
  });
  renderApp();
  const tree = await screen.findByRole("tree", { name: "Hierarquia do trabalho" });
  const details = within(await screen.findByRole("region", { name: delivery.title }));
  const execution = await details.findByText("Abrir execução");
  expect(execution.closest("a")?.getAttribute("href")).toBe(`/tasks/${technicalExecution.id}`);
  expect(details.getByText("Concluída")).toBeTruthy();
  expect(details.getByText("Tarefa de trabalho · Em revisão")).toBeTruthy();
  expect(details.getByText("PR 42")).toBeTruthy();
  expect(details.getByRole("button", { name: "Aceitar item de trabalho" })).toHaveProperty("disabled", true);
  expect(transition).not.toHaveBeenCalled();

  fireEvent.click(within(tree).getByText(followup.title));
  expect(await screen.findByText("Aguardando o aceite das dependências.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Delegar execução" })).toBeNull();
  fireEvent.click(within(await screen.findByRole("region", { name: followup.title })).getByRole("button", { name: delivery.title }));
  const pending = within(await screen.findByRole("region", { name: delivery.title }));
  fireEvent.click(pending.getByRole("checkbox", { name: "O trabalho foi integrado" }));
  fireEvent.click(pending.getByRole("button", { name: "Aceitar item de trabalho" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, delivery.id, { action: "accept", integrated: true }));
  expect(await pending.findByText("Tarefa de trabalho · Aceito")).toBeTruthy();

  fireEvent.click(within(tree).getByText(followup.title));
  expect(await screen.findByRole("button", { name: "Delegar execução" })).toBeTruthy();
  fireEvent.click(within(tree).getByText(delivery.title));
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
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Pedir ajustes" }));
  await waitFor(() => expect(transition).toHaveBeenCalledWith(project.id, work.id, { action: "request_changes" }));
  fireEvent.click(await screen.findByRole("button", { name: "Delegar nova execução" }));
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
  renderApp();
  expect(await screen.findByText("Política: Manual")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Aceitar item de trabalho" }));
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
