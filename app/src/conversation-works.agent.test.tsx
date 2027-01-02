import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Outlet, RouterProvider, createMemoryHistory, createRootRoute, createRoute, createRouter } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AssistantAction, type Project, type SystemInfo, type Task, type TaskEvent, type WorkflowRunDetail, type WorkflowRunItem, type WorkflowRunQuery, type WorkflowStepRun } from "@/api";
import type { DismissedAttention } from "@/lib/home-tasks";
import { attentionTaskKey } from "@/lib/home-tasks";
import { createAppRouter } from "@/router";
import { ChatView } from "@/components/ChatView";
import { SubtaskScope } from "@/components/SubtaskPanel";
import { TaskWorkspaceProvider } from "@/lib/task-workspace";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = "2026-12-01T12:00:00Z";
const recent = new Date(Date.now() - 60_000).toISOString();

const project: Project = { id: "p1", name: "Loja", path: "/home/dev/loja", created_at: ts };

const chat: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "rode a correção no projeto X",
  cwd: "/dados/assistant",
  role: "Assistente",
  autonomy: "read_only",
  status: "completed",
  chat: true,
  created_at: ts,
  started_at: ts,
  finished_at: ts,
  exit_code: 0,
  session_id: "s1",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
  meta: { "assistant.role": "conversation" },
};

const task = (id: string, extra: Partial<Task> = {}): Task => ({ ...taskDefaults,
  ...chat,
  id,
  parent_id: chat.id,
  root_id: chat.id,
  role: null,
  chat: false,
  meta: {},
  title: id,
  prompt: id,
  cwd: "/home/dev/loja",
  status: "running",
  created_at: recent,
  started_at: recent,
  finished_at: null,
  exit_code: null,
  summary: null,
  ...extra,
});

const step = (run: string, id: string, extra: Partial<WorkflowStepRun> = {}): WorkflowStepRun => ({
  run, step: id, status: "pending", task: null, output: null, output_json: null, output_hash: null,
  truncated: false, started_at: null, finished_at: null, error: null, attempt: 0, corrections: 0,
  outputs: null, round: 0, feedback: null, ask: null, resumed_from: null, ...extra,
});

const source = `title: Corrigir bug
steps:
  - id: diagnostico
    name: Diagnóstico
    agent: claude_code
    prompt: "veja"
  - id: especificar
    name: Especificação
    agent: claude_code
    prompt: "escreva"
  - id: confirmar
    name: Você confirma
    type: confirm
    message: Pode aplicar?
  - id: aplicar
    name: Aplicar
    agent: claude_code
    prompt: "aplique"
`;

const runItem = (id: string, extra: Partial<WorkflowRunItem> = {}): WorkflowRunItem => ({
  id,
  workflow: "corrigir",
  title: "Corrigir bug",
  hash: "h",
  project: project.id,
  inputs: {},
  status: "running",
  started_at: recent,
  finished_at: null,
  error: null,
  waited_secs: 0,
  waiting_since: null,
  resumed_from: null,
  origin: "user",
  origin_id: chat.id,
  progress: { total: 4, done: 1, failed: 0, running: [] },
  ...extra,
});

const log = (taskId: string, events: object[]) => events.map((event, i) => ({ task_id: taskId, seq: i + 1, ts, ...event }) as TaskEvent);

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

let tree: Task[] = [];
let runs: WorkflowRunItem[] = [];
let details: Record<string, WorkflowRunDetail> = {};
let events: Record<string, TaskEvent[]> = {};
let tasks: Record<string, Task> = {};
let actions: AssistantAction[] | Promise<AssistantAction[]> = [];
let push: (message: unknown) => void;
let runQueries: Array<WorkflowRunQuery | undefined> = [];

class FakeSocket {
  onopen?: () => void;
  onmessage?: (event: { data: string }) => void;
  constructor() {
    queueMicrotask(() => this.onopen?.());
    push = (message) => this.onmessage?.({ data: JSON.stringify(message) });
  }
  send() {}
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  tree = [];
  runs = [];
  details = {};
  events = {};
  tasks = {};
  actions = [];
  runQueries = [];
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
  vi.spyOn(api, "workflows").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockImplementation(async () => [chat, ...tree.filter((one) => one.id !== chat.id)]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === chat.id) return chat;
    const found = tasks[id] ?? tree.find((one) => one.id === id);
    if (found) return found;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockImplementation(async () => tree);
  vi.spyOn(api, "events").mockImplementation(async (id) => events[id] ?? []);
  vi.spyOn(api, "recentEvents").mockImplementation(async (id) => events[id] ?? []);
  vi.spyOn(api, "assistantActions").mockImplementation(async () => await actions);
  vi.spyOn(api, "workflowRuns").mockImplementation(async (query) => {
    runQueries.push(query);
    return runs;
  });
  vi.spyOn(api, "workflowRun").mockImplementation(async (id) => {
    const found = details[id];
    if (!found) throw new ApiError("execução não encontrada", 404);
    return found;
  });
});

afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

function renderApp(route: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  const view = render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { client, router, view };
}

const field = () => screen.findByRole("textbox", { name: "Continuar a conversa" }) as Promise<HTMLTextAreaElement>;
const worksBox = () => screen.findByRole("region", { name: "Trabalhos desta conversa" });
const trigger = (box: HTMLElement) => within(box).getByRole("button", { name: /Trabalhos desta conversa/ });

function setupTree(taskList: Task[]) {
  tree = [chat, ...taskList];
  for (const one of taskList) tasks[one.id] = one;
}

test("junta tarefa delegada e workflow da conversa, filtra o resto e consulta as execuções por origem", async () => {
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Conferir o README", started_at: recent });
  const other = task("33333333-2222-3333-4444-555555555555", { title: "Outra conversa", parent_id: "outra", root_id: "outra" });
  setupTree([child, other]);
  runs = [runItem("r1"), runItem("r2", { title: "De outra conversa", origin_id: "outra" })];
  details.r1 = { run: { ...runs[0]!, source }, steps: [step("r1", "diagnostico", { status: "running" })] };
  renderApp(`/chat/${chat.id}`);
  const box = within(await worksBox());
  expect(await box.findByText("Conferir o README")).toBeTruthy();
  expect(box.getByText("Corrigir bug")).toBeTruthy();
  expect(box.queryByText("Outra conversa")).toBeNull();
  expect(box.queryByText("De outra conversa")).toBeNull();
  expect(runQueries).toContainEqual({ origin: chat.id, limit: 20 });
  // O projeto aparece pelo nome do cadastro.
  expect(box.getAllByText("Loja").length).toBeGreaterThan(0);
});

test("conversa que não é do Assistente não consulta execuções", async () => {
  const plain: Task = { ...chat, id: "44444444-2222-3333-4444-555555555555", meta: {}, status: "completed" };
  vi.spyOn(api, "task").mockResolvedValue(plain);
  vi.spyOn(api, "tasks").mockResolvedValue([plain]);
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Tarefa da conversa", parent_id: plain.id, root_id: plain.id });
  tree = [plain, child];
  renderApp(`/chat/${plain.id}`);
  const box = within(await worksBox());
  expect(await box.findByText("Tarefa da conversa")).toBeTruthy();
  expect(runQueries.every((query) => query?.origin === undefined)).toBe(true);
});

test("sem trabalho, a caixa não existe no DOM", async () => {
  tree = [chat];
  renderApp(`/chat/${chat.id}`);
  await field();
  await waitFor(() => expect(api.taskTree).toHaveBeenCalled());
  await waitFor(() => expect(api.assistantActions).toHaveBeenCalled());
  expect(screen.queryByRole("region", { name: "Trabalhos desta conversa" })).toBeNull();
  expect(document.querySelector("[data-works]")).toBeNull();
});

test("a confirmação pendente aparece com a pergunta, inclusive na linha recolhida, e Revisar e responder abre a execução", async () => {
  setupTree([]);
  const run = runItem("r1", { status: "waiting_human", waiting_since: recent, progress: { total: 4, done: 2, failed: 0, running: ["confirmar"] } });
  runs = [run];
  details.r1 = {
    run: { ...run, source },
    steps: [
      step("r1", "diagnostico", { status: "succeeded" }),
      step("r1", "especificar", { status: "succeeded" }),
      step("r1", "confirmar", { status: "running", started_at: recent, ask: { message: "Pode aplicar?" } }),
      step("r1", "aplicar"),
    ],
  };
  const { router } = renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  expect(await within(box).findByText("Pode aplicar?")).toBeTruthy();
  expect(within(box).getByText("2 de 4 passos")).toBeTruthy();
  expect(within(box).getAllByText("Espera você").length).toBeGreaterThan(0);
  const question = within(box).getByText("Pode aplicar?").closest("div")!;
  const review = within(question).getByRole("link", { name: "Revisar e responder" });
  expect(review.getAttribute("href")).toContain("tab=runs");
  expect(review.getAttribute("href")).toContain("run=r1");
  fireEvent.click(trigger(box));
  await waitFor(() => expect(trigger(box).getAttribute("aria-expanded")).toBe("false"));
  // Recolhida, a linha diz quantos esperam você e o passo atual do primeiro workflow.
  expect(trigger(box).textContent).toContain("1 espera você");
  expect(await within(box).findByText(/Você confirma/)).toBeTruthy();
  fireEvent.click(trigger(box));
  fireEvent.click(await within(box).findByRole("link", { name: "Revisar e responder" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/workflows"));
  expect(router.state.location.search).toMatchObject({ tab: "runs", run: "r1" });
});

test("eventos do WebSocket mudam estado e passo da tarefa e do workflow sem recarregar", async () => {
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Conferir o README" });
  setupTree([child]);
  events[child.id] = log(child.id, [
    { type: "user_message", text: "conferir" },
    { type: "tool_call", id: "c1", name: "Bash", input: { command: "cargo test" } },
  ]);
  const run = runItem("r1", { progress: { total: 4, done: 1, failed: 0, running: ["diagnostico"] } });
  runs = [run];
  details.r1 = { run: { ...run, source }, steps: [step("r1", "diagnostico", { status: "running", started_at: recent }), step("r1", "especificar"), step("r1", "confirmar"), step("r1", "aplicar")] };
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  // Abre o workflow e confere o passo em andamento.
  fireEvent.click(within(box).getByRole("button", { name: /Corrigir bug/ }));
  expect(await within(box).findByText("Diagnóstico")).toBeTruthy();
  expect(within(box).getByText("1 de 4 passos")).toBeTruthy();

  // O workflow anda: o evento do barramento relê a lista e o detalhe.
  const advanced = { ...run, progress: { total: 4, done: 2, failed: 0, running: ["especificar"] } };
  runs = [advanced];
  details.r1 = { run: { ...advanced, source }, steps: [step("r1", "diagnostico", { status: "succeeded", started_at: recent }), step("r1", "especificar", { status: "running", started_at: recent }), step("r1", "confirmar"), step("r1", "aplicar")] };
  act(() => push({ kind: "workflow_run_changed", data: { run: "r1" } }));
  expect(await within(box).findByText("Especificação")).toBeTruthy();
  expect(await within(box).findByText("2 de 4 passos")).toBeTruthy();

  // A tarefa delegada, aberta: a atividade aparece e o plano entra pelos eventos dela.
  fireEvent.click(within(box).getByRole("button", { name: /Conferir o README/ }));
  expect(await within(box).findByText(/cargo test/)).toBeTruthy();
  const planEvents = [
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Ler o README", "Escrever o resumo"], current: 2 } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
  ].map((event, i) => ({ task_id: child.id, seq: 3 + i, ts, ...event }) as TaskEvent);
  for (const event of planEvents) act(() => push({ kind: "task_event", data: event }));
  expect(await within(box).findByText("Ler o README")).toBeTruthy();
  expect(within(box).getByText("Escrever o resumo")).toBeTruthy();
  // A tarefa passa a esperar permissão pelo evento de estado.
  const waiting = { ...child, status: "running" as const, waiting: "permission" as const };
  tree = [chat, waiting];
  act(() => push({ kind: "task_updated", data: waiting }));
  expect(await within(box).findByRole("link", { name: "Abrir para responder" })).toBeTruthy();
});

test("tarefa com plano mostra os passos; sem plano, mostra a última atividade, e nunca porcentagem", async () => {
  const withPlan = task("22222222-2222-3333-4444-555555555555", { title: "Com plano" });
  const without = task("33333333-2222-3333-4444-555555555555", { title: "Sem plano", created_at: new Date(Date.now() - 120_000).toISOString(), started_at: new Date(Date.now() - 120_000).toISOString() });
  setupTree([withPlan, without]);
  events[withPlan.id] = log(withPlan.id, [
    { type: "user_message", text: "faça" },
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Diagnóstico", "Correção"], current: 2 } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
  ]);
  events[without.id] = log(without.id, [
    { type: "user_message", text: "faça" },
    { type: "tool_call", id: "c1", name: "Bash", input: { command: "pnpm test" } },
  ]);
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  // O primeiro da lista já abre sem escolha.
  expect(await within(box).findByText("Diagnóstico")).toBeTruthy();
  expect(within(box).getByText("Correção")).toBeTruthy();
  expect(within(box).queryByText(/%/)).toBeNull();
  expect(within(box).queryByText(/\d+ de \d+ passos/)).toBeNull();
  fireEvent.click(within(box).getByRole("button", { name: /Sem plano/ }));
  expect(await within(box).findByText(/pnpm test/)).toBeTruthy();
  expect(within(box).queryByText("Diagnóstico")).toBeNull();
  expect(within(box).queryByText(/%/)).toBeNull();
});

test("um trabalho aberto por vez; abrir a caixa recolhe o plano e abrir o plano recolhe a caixa, sem gravar planOpen", async () => {
  const chatRunning: Task = { ...chat, status: "running", finished_at: null };
  vi.spyOn(api, "task").mockResolvedValue(chatRunning);
  vi.spyOn(api, "tasks").mockResolvedValue([chatRunning]);
  events[chat.id] = log(chat.id, [
    { type: "user_message", text: "planeje" },
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Um", "Dois"], current: 1 } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
    { type: "tool_call", id: "o", name: "mcp__agent_vision__update_plan", input: { steps: ["Um", "Dois"], current: 1 } },
    { type: "tool_result", id: "o", output: "ok", is_error: false },
  ]);
  const a = task("22222222-2222-3333-4444-555555555555", { title: "Primeira" });
  const b = task("33333333-2222-3333-4444-555555555555", { title: "Segunda", started_at: new Date(Date.now() - 120_000).toISOString() });
  tree = [chatRunning, a, b];
  runs = [runItem("r1")];
  details.r1 = { run: { ...runs[0]!, source }, steps: [step("r1", "diagnostico", { status: "running" })] };
  renderApp(`/chat/${chat.id}`);
  const planTrigger = await screen.findByRole("button", { name: /^Plano · / });
  await waitFor(() => expect(planTrigger.getAttribute("aria-expanded")).toBe("true"));
  const box = await worksBox();
  // Ao lado do plano, a caixa começa recolhida.
  await waitFor(() => expect(trigger(box).getAttribute("aria-expanded")).toBe("false"));

  fireEvent.click(trigger(box));
  await waitFor(() => expect(trigger(box).getAttribute("aria-expanded")).toBe("true"));
  await waitFor(() => expect(planTrigger.getAttribute("aria-expanded")).toBe("false"));
  // Um trabalho aberto: o primeiro da lista abre; abrir o segundo fecha o primeiro.
  const rows = within(box).getAllByRole("button").filter((button) => button.hasAttribute("data-work-trigger"));
  expect(rows.length).toBeGreaterThanOrEqual(2);
  const [one, two] = rows;
  expect(one!.getAttribute("aria-expanded")).toBe("true");
  expect(two!.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(two!);
  await waitFor(() => expect(two!.getAttribute("aria-expanded")).toBe("true"));
  expect(one!.getAttribute("aria-expanded")).toBe("false");

  // Abrir o plano recolhe a caixa e não grava a preferência (ela não mudou).
  fireEvent.click(planTrigger);
  await waitFor(() => expect(planTrigger.getAttribute("aria-expanded")).toBe("true"));
  await waitFor(() => expect(trigger(box).getAttribute("aria-expanded")).toBe("false"));
  const settings = JSON.parse(localStorage.getItem("av.settings") ?? "{}") as Record<string, unknown>;
  expect(settings.planOpen).toBeUndefined();
});

test("falha some ao dispensar e ao abrir pelo atalho, preservando as outras chaves gravadas", async () => {
  const failed = task("22222222-2222-3333-4444-555555555555", { title: "Tarefa que falhou", status: "failed", finished_at: recent, summary: "Deu erro." });
  const other = task("33333333-2222-3333-4444-555555555555", { title: "Outra que falhou", status: "failed", finished_at: recent, summary: "Outro erro." });
  setupTree([failed, other]);
  localStorage.setItem("av.attention.dismissed", JSON.stringify({ outro: "fica" }));
  const send = vi.spyOn(api, "sendMessage");
  const { router } = renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  expect(await within(box).findByText("Tarefa que falhou")).toBeTruthy();
  // Só falha tem X.
  const dismiss = within(box).getByRole("button", { name: "Dispensar a falha de Tarefa que falhou" });
  expect(within(box).queryByRole("button", { name: /Dispensar.*Outra que falhou/ })).toBeTruthy();
  dismiss.focus();
  fireEvent.click(dismiss);
  await waitFor(() => expect(within(box).queryByText("Tarefa que falhou")).toBeNull());
  const input = await field();
  await waitFor(() => expect(document.activeElement).toBe(input));
  const stored = JSON.parse(localStorage.getItem("av.attention.dismissed") ?? "{}") as DismissedAttention;
  expect(stored.outro).toBe("fica");
  const key = attentionTaskKey(failed.id);
  expect(typeof stored[key]).toBe("string");

  // Abrir a falha pelo atalho também conta como vista.
  fireEvent.click(within(box).getByRole("link", { name: "Abrir Outra que falhou" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${other.id}`));
  const afterShortcut = JSON.parse(localStorage.getItem("av.attention.dismissed") ?? "{}") as DismissedAttention;
  expect(afterShortcut.outro).toBe("fica");
  expect(typeof afterShortcut[key]).toBe("string");
  expect(typeof afterShortcut[attentionTaskKey(other.id)]).toBe("string");
  expect(send).not.toHaveBeenCalled();
});

test("detalhe da execução falhou: a linha continua com o progresso e o corpo diz o erro com o atalho", async () => {
  setupTree([]);
  runs = [runItem("r1", { progress: { total: 3, done: 2, failed: 0, running: ["aplicar"] } })];
  details = {};
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  expect(await within(box).findByText("Corrigir bug")).toBeTruthy();
  expect(await within(box).findByText("Não foi possível ler os passos.")).toBeTruthy();
  expect(within(box).getByText("2 de 3 passos")).toBeTruthy();
  expect(within(box).getAllByRole("link", { name: "Abrir Corrigir bug" }).length).toBeGreaterThanOrEqual(2);
});

test("enquanto os pedidos do Assistente carregam, as tarefas não piscam na caixa", async () => {
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Tarefa do plano" });
  setupTree([child]);
  const pending = deferred<AssistantAction[]>();
  actions = pending.promise;
  renderApp(`/chat/${chat.id}`);
  await waitFor(() => expect(api.assistantActions).toHaveBeenCalled());
  await field();
  expect(screen.queryByText("Tarefa do plano")).toBeNull();
  await act(async () => { pending.resolve([]); });
  expect((await worksBox()).textContent).toContain("Tarefa do plano");
});

test("clicar nos botões da caixa não envia a mensagem escrita no campo", async () => {
  const failed = task("22222222-2222-3333-4444-555555555555", { title: "Falhou", status: "failed", finished_at: recent, summary: "Erro." });
  setupTree([failed]);
  const send = vi.spyOn(api, "sendMessage");
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  const input = await field();
  fireEvent.input(input, { target: { value: "mensagem escrita que não pode sair" } });
  fireEvent.click(within(box).getAllByRole("button").find((button) => button.hasAttribute("data-work-trigger") && button.textContent?.includes("Falhou"))!);
  fireEvent.click(trigger(box));
  await waitFor(() => expect(trigger(box).getAttribute("aria-expanded")).toBe("false"));
  fireEvent.click(trigger(box));
  fireEvent.click(within(box).getByRole("button", { name: "Dispensar a falha de Falhou" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Trabalhos desta conversa" })).toBeNull());
  expect(send).not.toHaveBeenCalled();
  expect((await field()).value).toBe("mensagem escrita que não pode sair");
});

test("trabalho que some sozinho só leva o foco se ele estava na linha", async () => {
  const first = task("22222222-2222-3333-4444-555555555555", { title: "Primeira" });
  const second = task("33333333-2222-3333-4444-555555555555", { title: "Segunda", started_at: new Date(Date.now() - 120_000).toISOString(), created_at: new Date(Date.now() - 120_000).toISOString() });
  setupTree([first, second]);
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  const link = await within(box).findByRole("link", { name: "Abrir Primeira" });
  link.focus();
  expect(document.activeElement).toBe(link);
  const done = { ...first, status: "completed" as const, finished_at: recent };
  tree = [chat, done, second];
  act(() => push({ kind: "task_updated", data: done }));
  await waitFor(() => expect(within(box).queryByText("Primeira")).toBeNull());
  await waitFor(() => {
    const active = document.activeElement as HTMLElement | null;
    expect(active?.hasAttribute("data-work-trigger")).toBe(true);
    expect(active?.textContent).toContain("Segunda");
  });
});

test("trabalho que termina sai da caixa; remontar o app com um trabalho rodando o mostra de novo", async () => {
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Tarefa rodando" });
  setupTree([child]);
  const first = renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  expect(await within(box).findByText("Tarefa rodando")).toBeTruthy();
  const done = { ...child, status: "completed" as const, finished_at: recent };
  tree = [chat, done];
  act(() => push({ kind: "task_updated", data: done }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Trabalhos desta conversa" })).toBeNull());
  first.view.unmount();
  cleanup();
  tree = [chat, child];
  renderApp(`/chat/${chat.id}`);
  const remounted = await worksBox();
  expect(await within(remounted).findByText("Tarefa rodando")).toBeTruthy();
});

test("a caixa não aparece no cartão do Ao vivo", async () => {
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Tarefa do cartão" });
  setupTree([child]);
  runs = [runItem("r1")];
  details.r1 = { run: { ...runs[0]!, source }, steps: [step("r1", "diagnostico", { status: "running" })] };
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const root = createRootRoute({ component: () => <Outlet /> });
  const card = createRoute({ getParentRoute: () => root, path: "/card", component: () => <TaskWorkspaceProvider><SubtaskScope value={null}><ChatView task={chat} compact="card" /></SubtaskScope></TaskWorkspaceProvider> });
  const empty = () => null;
  const router = createRouter({
    routeTree: root.addChildren([
      card,
      createRoute({ getParentRoute: () => root, path: "/tasks/$taskId", component: empty }),
      createRoute({ getParentRoute: () => root, path: "/chat/$taskId", component: empty }),
      createRoute({ getParentRoute: () => root, path: "/workflows", component: empty, validateSearch: (s: Record<string, unknown>) => s }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/card"] }),
  });
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await field();
  await waitFor(() => expect(api.taskTree).toHaveBeenCalled());
  expect(screen.queryByRole("region", { name: "Trabalhos desta conversa" })).toBeNull();
  expect(document.querySelector("[data-works]")).toBeNull();
});

test("passo pulado ou cancelado mostra o selo, não diz A fazer e o erro fica em tom neutro", async () => {
  setupTree([]);
  const run = runItem("r1", { progress: { total: 4, done: 2, failed: 0, running: ["aplicar"] } });
  runs = [run];
  details.r1 = {
    run: { ...run, source },
    steps: [
      step("r1", "diagnostico", { status: "succeeded", started_at: recent }),
      step("r1", "especificar", { status: "skipped", error: "condição falsa", cause: { kind: "condition" } }),
      step("r1", "confirmar", { status: "cancelled" }),
      step("r1", "aplicar", { status: "running", started_at: recent }),
    ],
  };
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  const skippedName = await within(box).findByText("Especificação");
  const skippedLine = skippedName.parentElement!;
  expect(within(skippedLine).getAllByText("Pulado").length).toBeGreaterThan(0);
  expect(within(skippedLine).queryByText("A fazer:")).toBeNull();
  const error = within(box).getByText("A condição não foi atendida.");
  expect(error.className).toContain("text-muted-fg");
  expect(error.className).not.toContain("text-failed");
  expect(within(box).getAllByText("Cancelado").length).toBeGreaterThan(0);
  expect(box.querySelectorAll("li > li").length).toBe(0);
});

test("tarefa que falhou com plano incompleto mostra os passos e o resumo", async () => {
  const failed = task("22222222-2222-3333-4444-555555555555", {
    title: "Falhou no meio", status: "failed", finished_at: recent, summary: "Faltou permissão.",
  });
  setupTree([failed]);
  events[failed.id] = log(failed.id, [
    { type: "user_message", text: "faça" },
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Ler", "Escrever"], current: 1 } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
  ]);
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  expect(await within(box).findByText("Ler")).toBeTruthy();
  expect(within(box).getByText("Escrever")).toBeTruthy();
  expect(await within(box).findByText("Faltou permissão.")).toBeTruthy();
});

test("laço com duas confirmações e pergunta de agent mostram os botões e não aninham itens de lista", async () => {
  setupTree([]);
  const run = runItem("r1", { status: "waiting_human", waiting_since: recent });
  runs = [run];
  details.r1 = {
    run: { ...run, source },
    steps: [
      step("r1", "diagnostico", { status: "running", question: "tarefa-da-pergunta" }),
      step("r1", "especificar", { status: "running" }),
      step("r1", "especificar[0]", { status: "running", ask: { message: "Aprovar rodada 1?" } }),
      step("r1", "especificar[1]", { status: "running", ask: { message: "Aprovar rodada 2?" } }),
      step("r1", "confirmar"),
      step("r1", "aplicar"),
    ],
  };
  renderApp(`/chat/${chat.id}`);
  const box = await worksBox();
  expect(await within(box).findByText("Aprovar rodada 1?")).toBeTruthy();
  expect(within(box).getByText("Aprovar rodada 2?")).toBeTruthy();
  expect(within(box).getByText("O agent fez uma pergunta a você.")).toBeTruthy();
  expect(within(box).getAllByRole("link", { name: "Revisar e responder" })).toHaveLength(2);
  expect(within(box).getByRole("link", { name: "Abrir para responder" })).toBeTruthy();
  expect(within(box).getByText("0/2")).toBeTruthy();
  expect(box.querySelectorAll("li > li").length).toBe(0);
});

test("sem trabalhos, o plano não continua recolhido pela caixa que sumiu", async () => {
  const chatRunning: Task = { ...chat, status: "running", finished_at: null };
  vi.spyOn(api, "task").mockResolvedValue(chatRunning);
  vi.spyOn(api, "tasks").mockResolvedValue([chatRunning]);
  events[chat.id] = log(chat.id, [
    { type: "user_message", text: "planeje" },
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Um", "Dois"], current: 1 } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
  ]);
  const child = task("22222222-2222-3333-4444-555555555555", { title: "Única" });
  tree = [chatRunning, child];
  renderApp(`/chat/${chat.id}`);
  const planTrigger = await screen.findByRole("button", { name: /^Plano · / });
  await waitFor(() => expect(planTrigger.getAttribute("aria-expanded")).toBe("true"));
  const box = await worksBox();
  await waitFor(() => expect(trigger(box).getAttribute("aria-expanded")).toBe("false"));
  fireEvent.click(trigger(box));
  await waitFor(() => expect(planTrigger.getAttribute("aria-expanded")).toBe("false"));
  const done = { ...child, status: "completed" as const, finished_at: recent };
  tree = [chatRunning, done];
  act(() => push({ kind: "task_updated", data: done }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Trabalhos desta conversa" })).toBeNull());
  await waitFor(() => expect(planTrigger.getAttribute("aria-expanded")).toBe("true"));
  const settings = JSON.parse(localStorage.getItem("av.settings") ?? "{}") as Record<string, unknown>;
  expect(settings.planOpen).toBeUndefined();
});
