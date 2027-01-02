import { createAgent } from "@ui-sdk/react/agent";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AssistantAction, type Bot, type PlannedWorkItem, type PlanState, type Project, type Task } from "@/api";
import { ledOrchestrations } from "@/lib/led-orchestrations";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const chat: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "cadastra a loja", cwd: "/dados/assistant",
  role: "Assistente", model: null, autonomy: "read_only", isolated: false, status: "completed", chat: true,
  created_at: "2026-12-14T00:00:00Z", started_at: "2026-12-14T00:00:00Z", finished_at: "2026-12-14T00:00:05Z",
  exit_code: 0, session_id: "s1", cost_usd: null, summary: "Pedi a sua aprovação.", retry_of: null, turns: 1,
  meta: { "assistant.role": "conversation" },
};

const project = { id: "p", name: "Loja", path: "/home/dev/loja", created_at: "2026-12-14T00:00:00Z" } as Project;
const direct: Task = { ...chat, prompt: "Integrar a loja", cwd: project.path, status: "review", isolated: true, meta: { "orchestration.role": "direct" },
  worktree: { path: "/wt/1", dir: "/wt/1", repo: project.path, branch: "av/1", base: "master", state: "active" } as Task["worktree"] };
const item: PlannedWorkItem = { id: "feature", project_id: "p", title: "Login", kind: "feature", criteria: ["Entra"], evidence: [], status: "in_progress",
  description: "", dependencies: [], revision: 1, integration_required: false, review_required: false, execution_id: chat.id, note: null, accepted_at: null, parent_id: null };
const step: PlannedWorkItem = { ...item, id: "api", kind: "task", title: "API", parent_id: item.id, execution_id: null, status: "open" };
const proposal: AssistantAction = {
  id: "aaaaaaaa-0000-0000-0000-000000000001", task_id: chat.id, tool: "plan_propose", summary: "Executar nesta conversa o plano Login",
  arguments: { plan: [item, step], referenced: [], new_plan: true, isolated: true, prompt: "", agent_label: "Claude Code", autonomy: "full", max_active: 3 },
  state: "pending", guarded: true, reason: "nada executa antes da sua aprovação", created_at: "2026-12-14T00:00:04Z",
};
const planState = (lead: PlannedWorkItem, over: Partial<PlanState> = {}): PlanState => ({
  version: "v1", policy: { paused: false, check: null }, next: "work", verified: false, proof: null, required: false, history: [], spent: 1.5,
  unknown: false, items: [step], lead,
  tasks: [{ id: lead.execution_id!, status: "running", agent: "codex", turns: 2, cost: 1, review: null, parent: null, role: null, previous: null,
    branch: null, commit: null, worktree: "active" }],
  ...over,
});

class FakeSocket {
  onopen: (() => void) | null = null;
  constructor() { queueMicrotask(() => this.onopen?.()); }
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([direct]);
  vi.spyOn(api, "task").mockResolvedValue(direct);
  vi.spyOn(api, "taskTree").mockResolvedValue([direct]);
  vi.spyOn(api, "taskReview").mockResolvedValue({ files: [], omitted: 0 } as never);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [], executions: [], links: [] });
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
});

afterEach(() => vi.unstubAllGlobals());

let client: QueryClient;

function renderApp(route: string) {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}


test("planejar abre uma orquestração só, no projeto, sem o assistente", async () => {
  const assistant = vi.spyOn(api, "openAssistant");
  const submit = vi.spyOn(api, "submit").mockResolvedValue(direct);
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  renderApp("/chat");
  const form = within(await screen.findByRole("form", { name: "Novo chat" }));
  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: "Integrar a loja" } });
  await createAgent({ allow: () => true }).act({ steps: [{ action: "press", ref: "Planejar com agents" }] });
  await screen.findByRole("heading", { name: "O que a equipe deve entregar?" });
  expect(form.getByDisplayValue("Integrar a loja")).toBeTruthy();
  expect(submit).not.toHaveBeenCalled();
  expect(form.getByRole("combobox", { name: "Projeto do plano" }).textContent).toContain("Loja");
  expect(form.getByText(/^Só leitura até você aprovar o plano/)).toBeTruthy();
  // A autonomia não se escolhe: é a aprovação do plano que a muda.
  expect(form.queryByRole("combobox", { name: /utonomia/ })).toBeNull();
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  const sent = submit.mock.calls[0]![0];
  expect(sent).toMatchObject({ cwd: project.path, chat: true, isolated: true, meta: { "orchestration.role": "direct" } });
  expect(sent.meta).not.toHaveProperty("assistant.role");
  // As regras vão à parte do que foi escrito.
  expect(sent.prompt).toBe("Integrar a loja");
  expect(sent.parts).toMatchObject([{ type: "plan", text: expect.stringContaining("plan_propose") }]);
  expect(JSON.stringify(sent.parts)).not.toContain("task_delegate");
  expect(assistant).not.toHaveBeenCalled();
});

test("com mais de um projeto, orquestrar espera a escolha; sem nenhum, pede um", async () => {
  const other = { ...project, id: "q", name: "Site", path: "/home/dev/site" };
  vi.spyOn(api, "projects").mockResolvedValue([project, other]);
  const { unmount } = renderApp("/chat?coordinate=true");
  let form = within(await screen.findByRole("form", { name: "Novo chat" }));
  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: "Integrar" } });
  expect(await form.findByText("Escolha o projeto do plano para enviar.")).toBeTruthy();
  expect((form.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(true);
  unmount();
  vi.spyOn(api, "projects").mockResolvedValue([]);
  renderApp("/chat?coordinate=true");
  form = within(await screen.findByRole("form", { name: "Novo chat" }));
  expect(await form.findByText(/^Cadastre um projeto para orquestrar/)).toBeTruthy();
  expect((form.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(true);
});

test("a proposta é revista e aprovada na própria conversa, que passa a mostrar a execução", async () => {
  let current = proposal;
  vi.spyOn(api, "assistantActions").mockImplementation(async () => [current]);
  let task = direct;
  vi.spyOn(api, "task").mockImplementation(async () => task);
  vi.spyOn(api, "tasks").mockImplementation(async () => [task]);
  vi.spyOn(api, "plannedWorkOverview").mockImplementation(async () => ({ items: task === direct ? [] : [item], executions: [], links: [] }));
  const decide = vi.spyOn(api, "decideAssistantAction").mockImplementation(async () => (current = {
    ...proposal, state: "done", decided_by: "user", result: JSON.stringify({ id: chat.id, work_id: item.id, project: "Loja", coordinates: "esta conversa" }) }));
  vi.spyOn(api, "planState").mockResolvedValue(planState(item));
  renderApp(`/chat/${chat.id}`);
  const plan = within(await screen.findByRole("region", { name: "Plano desta conversa" }));
  // Com a worktree aberta o estado gravado é "para revisar", mas ainda não há entrega.
  expect((await screen.findAllByText("Ainda sem plano aprovado")).length).toBeGreaterThan(0);
  expect(screen.queryByText("Para revisar")).toBeNull();
  // Sem o nível do assistente, e com a edição e o aceite de sempre.
  expect(plan.queryByRole("combobox", { name: "Nível do assistente nesta conversa" })).toBeNull();
  expect(await plan.findByRole("button", { name: "Editar: API" })).toBeTruthy();
  expect(plan.getByRole("button", { name: "Aceitar: API" })).toBeTruthy();
  fireEvent.click(plan.getByRole("button", { name: `Aprovar: ${proposal.summary}` }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, proposal.id, true, 0));
  task = { ...direct, autonomy: "full", turns: 2 };
  void client.invalidateQueries();
  // Aprovado, o daemon sobe a autonomia e liga o objetivo à conversa: o estado é o da orquestração, não "para revisar".
  expect((await screen.findAllByText("1 orquestração em andamento")).length).toBeGreaterThan(0);
  expect(screen.queryByText("Ainda sem plano aprovado")).toBeNull();
  // O painel é o da própria conversa: nada de link para outra execução.
  fireEvent.click(await plan.findByRole("button", { name: "Login" }));
  expect(await plan.findByRole("button", { name: "Pausar plano" })).toBeTruthy();
  expect(plan.queryByRole("link", { name: "Abrir execução do coordenador" })).toBeNull();
});

test("minimizar o cartão deixa a faixa com o que espera, vale ao voltar, e uma proposta nova o abre de novo", async () => {
  let actions = [proposal];
  vi.spyOn(api, "assistantActions").mockImplementation(async () => actions);
  const reopen = () => { cleanup(); renderApp(`/tasks/${direct.id}`); };
  const toggle = () => screen.findByRole("button", { name: /^1 pedido esperando você/ });
  renderApp(`/tasks/${direct.id}`);
  expect((await toggle()).getAttribute("aria-expanded")).toBe("true");
  expect(screen.getByRole("button", { name: /^Aprovar/ })).toBeTruthy();

  fireEvent.click(await toggle());
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Aprovar/ })).toBeNull());
  expect((await toggle()).getAttribute("aria-expanded")).toBe("false");
  // A faixa diz o plano que espera, sem aprovar nem recusar por ali.
  expect((await toggle()).textContent).toContain("Login");

  // Aceitar um item é do usuário: não reabre. Voltar à conversa também não.
  actions = [{ ...proposal, arguments: { ...(proposal.arguments as object), accepted: ["api"], version: 1 } }];
  reopen();
  expect((await toggle()).getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(await toggle());
  expect(await screen.findByText("1 de 2 itens aceitos")).toBeTruthy();
  fireEvent.click(await toggle());

  // O assistente refez a mesma proposta.
  actions = [{ ...proposal, arguments: { ...(proposal.arguments as object), revised: { api: null } } }];
  reopen();
  expect((await toggle()).getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(await toggle());

  // Outra proposta chegou.
  actions = [{ ...proposal, id: "aaaaaaaa-0000-0000-0000-000000000002" }];
  reopen();
  expect((await toggle()).getAttribute("aria-expanded")).toBe("true");
});

test("com o plano em execução, minimizar deixa a faixa com o nome e o andamento, e expandir o traz de volta", async () => {
  const done = { ...proposal, state: "done" as const, decided_by: "user" as const, result: JSON.stringify({ id: chat.id, work_id: item.id, project: "Loja" }) };
  vi.spyOn(api, "assistantActions").mockResolvedValue([done]);
  vi.spyOn(api, "planState").mockResolvedValue(planState(item));
  renderApp(`/chat/${chat.id}`);
  const plan = within(await screen.findByRole("region", { name: "Plano desta conversa" }));
  expect(await plan.findByRole("button", { name: "Pausar plano" })).toBeTruthy();
  const toggle = plan.getByRole("button", { name: /^Plano desta conversa.*Minimizar$/ });
  fireEvent.click(toggle);
  await waitFor(() => expect(plan.queryByRole("button", { name: "Pausar plano" })).toBeNull());
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(toggle.textContent).toMatch(/· Login.*Expandir$/);
  fireEvent.click(toggle);
  expect(await plan.findByRole("button", { name: "Pausar plano" })).toBeTruthy();
});

test("minimizado, a faixa conta as decisões de todos os planos, também com um pedido esperando", async () => {
  const other = "22222222-2222-3333-4444-555555555555";
  const done = (id: string, n: number): AssistantAction => ({ ...proposal, id: `aaaaaaaa-0000-0000-0000-00000000000${n}`, state: "done", decided_by: "user",
    result: JSON.stringify({ id, work_id: item.id, project: "Loja" }) });
  const asking = planState({ ...item, title: "Vitrine", execution_id: other }, { next: "decision", decisions: ["decision"] });
  asking.tasks = asking.tasks.map((row) => ({ ...row, asking: true, question: "Qual porta?" }));
  let actions = [done(other, 1), done(chat.id, 2)];
  vi.spyOn(api, "assistantActions").mockImplementation(async () => actions);
  vi.spyOn(api, "planState").mockImplementation(async (id) => (id === other ? asking : planState(item)));
  renderApp(`/chat/${chat.id}`);
  // Só o segundo plano pede decisão, e a faixa leva o nome do primeiro.
  fireEvent.click(await screen.findByRole("button", { name: /^Plano desta conversa/ }));
  await waitFor(() => expect(screen.getByRole("button", { name: /^Plano desta conversa/ }).textContent).toMatch(/· Login.*· Precisa de você 1Expandir$/));

  cleanup();
  actions = [...actions, { ...proposal, id: "aaaaaaaa-0000-0000-0000-000000000003" }];
  renderApp(`/chat/${chat.id}`);
  fireEvent.click(await screen.findByRole("button", { name: /^1 pedido esperando você/ }));
  await waitFor(() => expect(screen.getByRole("button", { name: /^1 pedido esperando você/ }).textContent).toMatch(/· Login· Precisa de você 1Ver e decidir$/));
});

test("sem proposta, a mensagem preparada pede plan_propose, e a central leva à conversa", async () => {
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  renderApp("/orchestration");
  await screen.findByText("O turno terminou sem proposta para aprovar");
  fireEvent.click(screen.getByText("Abrir conversa"));
  fireEvent.click(await screen.findByRole("button", { name: "Preparar pedido de proposta" }));
  const field = (await screen.findByDisplayValue(/Ainda não aprovo a execução/)) as HTMLTextAreaElement;
  expect(field.value).toContain("plan_propose");
  expect(field.value).not.toContain("task_delegate");
});

test("a proposta pendente tem uma linha só na caixa de entrada", async () => {
  vi.spyOn(api, "assistantActions").mockResolvedValue([proposal]);
  vi.spyOn(api, "approvals").mockResolvedValue([{ task: direct, actions: [proposal] }]);
  renderApp("/orchestration");
  fireEvent.click(await screen.findByRole("button", { name: "1 aguardando você" }));
  const inbox = within(await screen.findByRole("dialog"));
  expect(inbox.getAllByRole("listitem")).toHaveLength(1);
  expect(inbox.getByText(proposal.summary)).toBeTruthy();
  // O plano se lê e se edita na conversa: ninguém o aprova por uma linha.
  expect(inbox.queryByRole("button", { name: /^Aprovar/ })).toBeNull();
});

test("o assistente mostra estado e alterações de cada orquestração, e não aparece encerrado", async () => {
  const assistant: Task = { ...chat, meta: { "assistant.role": "conversation" } };
  const [one, two] = ["22222222-2222-3333-4444-555555555555", "33333333-2222-3333-4444-555555555555"].map((id): Task => ({
    ...direct, id, meta: {}, parent_id: assistant.id, root_id: assistant.id, autonomy: "full" })) as [Task, Task];
  const first = { ...item, execution_id: one.id };
  const second = { ...item, id: "outra", title: "Pagamento", execution_id: two.id };
  vi.spyOn(api, "task").mockImplementation(async (id) => [assistant, one, two].find((t) => t.id === id)!);
  vi.spyOn(api, "tasks").mockResolvedValue([assistant]);
  vi.spyOn(api, "taskTree").mockResolvedValue([assistant, one, two]);
  vi.spyOn(api, "taskReview").mockImplementation(async (id) => ({ files: id === one.id ? [{}, {}, {}] : [{}], omitted: 0 }) as never);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [first, second], executions: [], links: [] });
  vi.spyOn(api, "planState").mockImplementation(async (id) => planState(id === one.id ? first : second));
  vi.spyOn(api, "assistantActions").mockResolvedValue([first, second].map((lead, i) => ({
    ...proposal, id: `aaaaaaaa-0000-0000-0000-00000000000${i}`, tool: "task_delegate", state: "done" as const,
    result: JSON.stringify({ id: lead.execution_id, work_id: lead.id }) })));
  renderApp(`/chat/${chat.id}`);
  expect((await screen.findAllByText("2 orquestrações em andamento")).length).toBeGreaterThan(0);
  const actions = within(screen.getByRole("region", { name: "Mudanças do assistente" }));
  expect(await actions.findByText("Login")).toBeTruthy();
  expect(await actions.findByText("Pagamento")).toBeTruthy();
  await waitFor(() => expect(actions.getByText(/3 arquivos alterados/)).toBeTruthy());
  expect(actions.getByText(/1 arquivo alterado/)).toBeTruthy();
  // Nos detalhes, as alterações são as das orquestrações, e não zero.
  const changes = within(await screen.findByRole("region", { name: "Alterações" }));
  expect(await changes.findByText("4 arquivos alterados")).toBeTruthy();
  fireEvent.click(changes.getByRole("button"));
  const list = within(await changes.findByRole("list", { name: "Alterações das orquestrações" }));
  expect(list.getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Login3 arquivos alterados", "Pagamento1 arquivo alterado"]);
  expect(screen.queryByText("Concluída")).toBeNull();
});

test("a orquestração aceita, cancelada ou de outra conversa não conta como em andamento", () => {
  const assistant: Task = { ...chat, meta: { "assistant.role": "conversation" } };
  const child = (id: string, over: Partial<Task> = {}): Task => ({ ...chat, id, meta: {}, parent_id: assistant.id, ...over });
  const lead = (id: string, over: Partial<PlannedWorkItem> = {}): PlannedWorkItem => ({ ...item, id: `item-${id}`, execution_id: id, ...over });
  const tree = [assistant, child("a"), child("b"), child("c", { status: "cancelled" }), child("d"), child("e", { parent_id: "a" })];
  const items = [lead("a"), lead("b", { status: "accepted" }), lead("c"), lead("e")];
  // "d" é uma tarefa avulsa, sem item, e "e" é neta.
  expect(ledOrchestrations(assistant, tree, items).map((one) => [one.task.id, one.open])).toEqual([["a", true], ["b", false], ["c", false]]);
  expect(ledOrchestrations({ ...assistant, meta: {} }, tree, items)).toEqual([]);
});

test("orquestrando, um texto que começa por @bot não chama o bot antes do plano", async () => {
  vi.spyOn(api, "bots").mockResolvedValue([{ id: "b1", name: "Revisor", description: "", avatar: null } as unknown as Bot]);
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(direct);
  const bot = vi.spyOn(api, "runBot").mockResolvedValue(direct);
  renderApp("/chat?coordinate=true");
  const form = within(await screen.findByRole("form", { name: "Novo chat" }));
  // A barra de abas já leu os bots: a lista está no cache mesmo com a menção desligada aqui.
  await waitFor(() => expect(client.getQueryData(["bots"])).toBeTruthy());
  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: "@Revisor revise o login" } });
  await waitFor(() => expect((form.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
  expect(bot).not.toHaveBeenCalled();
});
