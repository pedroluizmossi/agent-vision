// Os avisos de ponta a ponta: o que chega pelo barramento, o cartão na tela e o clique. As conversas são fictícias.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { api, type AssistantAction, type Job, type PendingApproval, type Project, type SystemInfo, type Task, type TaskEvent, type WorkflowRunItem } from "@/api";
import type { AgentQuestion } from "@/bindings/core";
import { Notifications } from "@/components/Notifications";
import { setDnd } from "@/lib/dnd";
import { keys } from "@/lib/daemon";
import { closeSystemNotice, systemNotices } from "@/lib/system-notice";
import { isVisible, toolWindows } from "@/lib/tool-windows";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = "2026-12-01T10:00:00Z";
const running = {
  ...taskDefaults, id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", title: "Faxina", prompt: "limpe o disco", cwd: "/dev/loja",
  autonomy: "full", status: "running", created_at: ts, started_at: ts, finished_at: null, exit_code: null, session_id: "s1", cost_usd: null,
  summary: null, asking: false, retry_of: null, turns: 1, chat: true, meta: {},
} as unknown as Task;
const other = (n: number): Task => ({ ...running, id: `${n}`.repeat(8) + "-2222-3333-4444-555555555555", title: `Conversa ${n}` });
const question = (number: number, patch: Partial<AgentQuestion> = {}): AgentQuestion => ({
  number, text: `Qual caminho sigo no passo ${number}?`, options: ["Refazer", "Deixar como está"], recommended: "A", state: "open", created_at: ts, ...patch,
});
const asking = (...numbers: number[]): Task => ({ ...running, questions: numbers.map((n) => question(n)) });
const done = (task: Task, patch: Partial<Task> = {}): Task => ({ ...task, status: "completed", finished_at: "2026-12-01T10:05:00Z", summary: "Apaguei **oito** itens.", ...patch });

type Socket = { onopen?: () => void; onmessage?: (m: { data: string }) => void; onclose?: () => void };
let sockets: Socket[] = [];
let tasks: Map<string, Task>;
const bus = (kind: string, data?: unknown) => act(() => { sockets.at(-1)!.onmessage?.({ data: JSON.stringify({ kind, data }) }); });
const update = (task: Task) => {
  tasks.set(task.id, task);
  bus("task_updated", task);
};

const settings = (patch: object = {}) =>
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, notifyChannel: "app", ...patch }));

beforeEach(() => {
  settings();
  sockets = [];
  tasks = new Map();
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    readyState = 1;
    onopen?: () => void;
    constructor() { sockets.push(this as Socket); queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "loja", path: "/dev/loja" } as Project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ limits: {} } as SystemInfo);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat === true ? [...tasks.values()] : []));
  vi.spyOn(api, "task").mockImplementation(async (id) => tasks.get(id)!);
  vi.spyOn(api, "taskTree").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
});

afterEach(() => {
  cleanup();
  act(() => toast.dismiss());
  for (const { id } of systemNotices()) void closeSystemNotice(id);
  setDnd(null);
  localStorage.clear();
  vi.unstubAllGlobals();
});

async function open(path = "/usage") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /><Notifications /></QueryClientProvider>);
  await waitFor(() => expect(client.getQueryData(keys.projects)).toBeDefined());
  await waitFor(() => expect(sockets.length).toBeGreaterThan(0));
  return { client, router };
}

const region = () => screen.queryByRole("region", { name: /^Notificações/ });
const cards = () => { const at = region(); return at ? [...at.querySelectorAll<HTMLElement>('[data-slot="toast"]:not([data-ending-style])')] : []; };
const card = async (text: string | RegExp) =>
  within((await within(await screen.findByRole("region", { name: /^Notificações/ })).findByText(text)).closest<HTMLElement>('[data-slot="toast"]')!);
const shown = () => toast.toasts().length;

test("a mesma pergunta com várias atualizações avisa uma vez, com quem perguntou e o número", async () => {
  await open();
  const said = vi.spyOn(toast, "info");
  update(running);
  const asked = asking(18);
  update(asked);
  for (const turns of [2, 3, 4]) update({ ...asked, turns });
  update({ ...asked, status: "waiting" });
  update({ ...asked, status: "waiting", turns: 5 });
  // O turno acaba com ela ainda aberta: continua sendo a mesma.
  update(done(asked, { asking: true }));
  expect(said).toHaveBeenCalledTimes(1);
  expect(said.mock.calls[0]![0]).toBe("Faxina perguntou · pergunta #18");
  const notice = await card("Faxina perguntou");
  expect(notice.getByText(/^pergunta #18/)).toBeTruthy();
  expect(notice.getByText("Qual caminho sigo no passo 18?")).toBeTruthy();
  expect(cards()).toHaveLength(1);
  // Não some com o tempo dos outros avisos.
  expect(toast.toasts()[0]!.duration).toBe(Infinity);
});

test("a segunda pergunta avisa no mesmo cartão, e respondida ela devolve a primeira", async () => {
  await open();
  const said = vi.spyOn(toast, "info");
  update(running);
  update(asking(18));
  update(asking(18, 19));
  expect(said).toHaveBeenCalledTimes(2);
  expect(shown()).toBe(1);
  let notice = await card("Qual caminho sigo no passo 19?");
  expect(notice.getByText("E mais 1 pergunta aberta")).toBeTruthy();
  update({ ...running, questions: [question(18), question(19, { state: "answered" })] });
  notice = await card("Qual caminho sigo no passo 18?");
  expect(notice.queryByText(/E mais/)).toBeNull();
  expect(said).toHaveBeenCalledTimes(2);
});

test("a pergunta que apareceu com a conversa à vista avisa no fim do turno, se o usuário já saiu de lá", async () => {
  await open();
  window.location.hash = `#/chat/${running.id}`;
  update(running);
  update(asking(18));
  expect(shown()).toBe(0);
  window.location.hash = "";
  update({ ...asking(18), turns: 2 });
  expect(shown()).toBe(0);
  update(done(asking(18), { asking: true }));
  expect((await card("Faxina perguntou")).getByText("Qual caminho sigo no passo 18?")).toBeTruthy();
  expect(shown()).toBe(1);
});

test("o pedido de permissão não toma o lugar da pergunta que continua aberta", async () => {
  await open();
  update(running);
  update(asking(18));
  await card("Faxina perguntou");
  update({ ...asking(18), waiting: "permission" });
  await waitFor(() => expect(shown()).toBe(2));
  update({ ...asking(18), waiting: null });
  await waitFor(() => expect(shown()).toBe(1));
  expect(await card("Qual caminho sigo no passo 18?")).toBeTruthy();
});

test("a pergunta do fim do turno avisa quando ele acaba", async () => {
  await open();
  const said = vi.spyOn(toast, "info");
  update(running);
  const ended = done(running, { asking: true, summary: "Pergunta: Apago o cache?\nA) Sim (recomendada)\nB) Não" });
  update(ended);
  update({ ...ended, pinned: true });
  expect(said).toHaveBeenCalledTimes(1);
  const notice = await card("Apago o cache?");
  expect(notice.getByText(/^loja/)).toBeTruthy();
});

test.each([
  ["respondida", { questions: [question(18, { state: "answered" })] }],
  ["retirada", { questions: [question(18, { state: "withdrawn" as AgentQuestion["state"] })] }],
  ["com a conversa cancelada", { status: "cancelled" as const }],
])("a pergunta %s em outro lugar tira o aviso", async (_, patch) => {
  await open();
  update(running);
  update(asking(18));
  await card("Faxina perguntou");
  update({ ...asking(18), ...patch });
  await waitFor(() => expect(shown()).toBe(0));
});

test("respondida com o app desconectado, a releitura tira o aviso, e reconectar não o repete", async () => {
  await open();
  const said = vi.spyOn(toast, "info");
  update(running);
  update(asking(18));
  await card("Faxina perguntou");
  const before = sockets.length;
  act(() => sockets.at(-1)!.onclose?.());
  await waitFor(() => expect(sockets.length).toBeGreaterThan(before), { timeout: 3000 });
  await act(async () => {});
  update({ ...asking(18), turns: 2 });
  expect(said).toHaveBeenCalledTimes(1);
  tasks.set(running.id, { ...running, questions: [question(18, { state: "answered" })] });
  const again = sockets.length;
  act(() => sockets.at(-1)!.onclose?.());
  await waitFor(() => expect(sockets.length).toBeGreaterThan(again), { timeout: 3000 });
  await waitFor(() => expect(shown()).toBe(0));
});

test("Responder mostra as opções com a recomendada, manda a resposta e o aviso some", async () => {
  await open();
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue({ ...running, questions: [question(18, { state: "answered" })] });
  update(running);
  update(asking(18));
  const notice = await card("Faxina perguntou");
  expect(notice.queryByRole("button", { name: /Refazer/ })).toBeNull();
  fireEvent.click(notice.getByRole("button", { name: "Responder" }));
  const option = notice.getByRole("button", { name: /Refazer/ });
  expect(option.textContent).toContain("recomendada");
  // O foco vai ao grupo, e não a uma opção que um Enter segurado escolheria.
  expect(document.activeElement).toBe(notice.getByRole("group", { name: "Responder" }));
  // Outra pergunta chega com esta aberta: as opções não trocam debaixo do clique.
  update(asking(18, 19));
  fireEvent.click(notice.getByRole("button", { name: /Refazer/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(running.id, 18, { option: "A" }));
  await waitFor(() => expect(shown()).toBe(0));
});

test("se a resposta falha, o aviso fica e diz o erro", async () => {
  const { router } = await open();
  vi.spyOn(api, "answerQuestion").mockRejectedValue(new Error("O daemon não respondeu"));
  update(running);
  update(asking(18));
  const notice = await card("Faxina perguntou");
  fireEvent.click(notice.getByRole("button", { name: "Responder" }));
  fireEvent.click(notice.getByRole("button", { name: /Deixar como está/ }));
  expect((await notice.findByRole("alert")).textContent).toBe("O daemon não respondeu");
  expect(shown()).toBe(1);
  expect(router.state.location.pathname).toBe("/usage");
});

test("a pergunta sem opções abre a conversa com o foco no campo", async () => {
  const { router } = await open();
  update(running);
  update({ ...running, questions: [question(18, { options: [], recommended: undefined })] });
  const notice = await card("Faxina perguntou");
  fireEvent.click(notice.getByRole("button", { name: "Responder" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${running.id}`));
  await waitFor(() => expect(document.activeElement?.closest(".av-message-box")).toBeTruthy());
  expect(shown()).toBe(0);
});

test("o clique abre a conversa na pergunta do aviso, mesmo com outra aberta antes", async () => {
  const { router } = await open();
  update(asking(17));
  update(asking(17, 18));
  const notice = await card("Faxina perguntou");
  fireEvent.click(notice.getByText("Qual caminho sigo no passo 18?"));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${running.id}`));
  expect(await screen.findByText("Respondendo à pergunta #18")).toBeTruthy();
  expect(shown()).toBe(0);
});

test("fechar não abre a conversa", async () => {
  const { router } = await open();
  update(running);
  update(asking(18));
  const notice = await card("Faxina perguntou");
  fireEvent.click(notice.getByRole("button", { name: "Fechar notificação" }));
  await waitFor(() => expect(shown()).toBe(0));
  expect(router.state.location.pathname).toBe("/usage");
});

test("o fim conta o começo da resposta e abre a conversa; a falha conta a causa; a revisão diz que está pronta", async () => {
  const { router } = await open();
  update(running);
  update(done(running));
  let notice = await card("Faxina terminou");
  expect(notice.getByText("loja")).toBeTruthy();
  expect(notice.getByText("Apaguei oito itens.")).toBeTruthy();
  // O fim seguinte da mesma conversa troca o cartão.
  update({ ...running, turns: 2 });
  update(done(running, { status: "failed", failure: "network", finished_at: "2026-12-01T10:09:00Z" }));
  notice = await card("Faxina falhou");
  expect(notice.getByText(/^Problema de rede\./)).toBeTruthy();
  expect(shown()).toBe(1);
  const task = { ...running, id: other(2).id, chat: false, title: "Login" } as Task;
  update(task);
  update(done(task, { status: "review" }));
  notice = await card("Login: pronto para revisar");
  fireEvent.click(notice.getByRole("button", { name: "Abrir conversa" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${task.id}`));
});

test("a falha com a pergunta ainda à vista entra embaixo dela", async () => {
  await open();
  update(running);
  update(asking(18));
  update(done(asking(18), { status: "failed", failure: "network" }));
  const notice = await card("Faxina perguntou");
  expect(notice.getByText(/^Faxina falhou\. Problema de rede\./)).toBeTruthy();
  expect(shown()).toBe(1);
});

test("vários fins quase juntos viram dois avisos e um resumo", async () => {
  await open();
  for (const n of [2, 3, 4, 5, 6]) update(other(n));
  for (const n of [2, 3, 4, 5, 6]) update(done(other(n)));
  const more = await card("Mais 3 avisos");
  expect(more.getByText("Conversa 4 terminou · Conversa 5 terminou · Conversa 6 terminou")).toBeTruthy();
  expect(cards()).toHaveLength(3);
});

test("quem fala é o Assistente, o bot ou o preset, e não a CLI", async () => {
  vi.mocked(api.presets).mockResolvedValue([{ id: "pr1", name: "Revisor" }] as never);
  const { client } = await open();
  await client.fetchQuery({ queryKey: keys.presets, queryFn: () => api.presets() });
  const people: [string, Partial<Task>][] = [
    ["Assistente", { meta: { "assistant.role": "conversation" }, preset_id: "pr1" }],
    ["Vigia", { meta: { "bot.id": "b1", "bot.name": "Vigia" }, preset_id: "pr1" }],
    ["Revisor", { preset_id: "pr1" }],
    ["Faxina", {}],
  ];
  for (const [name, patch] of people) {
    const task = { ...running, ...patch };
    update(task);
    update(done(task));
    await card(`${name} terminou`);
    act(() => toast.dismiss());
  }
  expect(document.body.textContent).not.toContain("Claude Code terminou");
});

test("o custo avisa e abre a conversa", async () => {
  settings({ costAlertUsd: 1 });
  const { router } = await open();
  update({ ...running, cost_usd: 0.5 });
  update({ ...running, cost_usd: 1.5 });
  update({ ...running, cost_usd: 1.8 });
  const notice = await card(/^Faxina passou de/);
  expect(shown()).toBe(1);
  fireEvent.click(notice.getByRole("button", { name: "Abrir conversa" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${running.id}`));
});

test("o turno que acaba passando do valor dá os dois avisos", async () => {
  settings({ costAlertUsd: 1 });
  await open();
  update(running);
  // O daemon soma o custo e, logo em seguida, publica o fim.
  update({ ...running, cost_usd: 1.5 });
  update(done(running, { cost_usd: 1.5 }));
  await card(/^Faxina passou de/);
  await card("Faxina terminou");
  expect(shown()).toBe(2);
});

test("a execução de workflow parada abre nela e some quando deixa de esperar", async () => {
  const run = { id: "run-1", workflow: "entrega", status: "waiting_human", started_at: ts } as unknown as WorkflowRunItem;
  const runs = vi.spyOn(api, "workflowRuns").mockResolvedValue([run]);
  const { router } = await open();
  const waiting = { run: run.id, notice: { workflow: "entrega", status: "waiting_human", detail: "Publico a versão?" } };
  bus("workflow_run_changed", waiting);
  await card("O workflow entrega espera você");
  expect(toast.toasts()[0]!.duration).toBe(Infinity);
  await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
  runs.mockResolvedValue([{ ...run, status: "running" }]);
  bus("workflow_run_changed", { run: run.id });
  await waitFor(() => expect(shown()).toBe(0));
  runs.mockResolvedValue([run]);
  bus("workflow_run_changed", waiting);
  fireEvent.click((await card("O workflow entrega espera você")).getByRole("button", { name: "Abrir execução" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/workflows"));
  expect(router.state.location.search).toMatchObject({ tab: "runs", run: run.id });
});

test("o job abre a Atividade, e o item de trabalho, a janela dele", async () => {
  settings({ notifyWorkItems: true });
  await open();
  const job = { id: "j1", kind: "benchmarks.refresh", target: "", status: "running", started_at: ts, cancellable: false } as Job;
  bus("job_changed", job);
  bus("job_changed", { ...job, status: "done", finished_at: ts });
  fireEvent.click(await screen.findByRole("button", { name: "Abrir Atividade" }));
  expect(isVisible(toolWindows.get(), "activity")).toBe(true);
  bus("work_watch_changed", { changes: [{ provider: "github", id: "7", title: "Erro no login", url: "https://github.com/a/b/issues/7", kind: "state", from: "open", to: "closed", at: ts, projects: ["p1"], seen: false }] });
  fireEvent.click((await card("#7 Erro no login")).getByRole("button", { name: "Abrir item" }));
  expect(isVisible(toolWindows.get(), "workItems")).toBe(true);
});

test("o pedido de um bot se responde no aviso, e some quando é decidido em outro lugar", async () => {
  const bot = { ...running, meta: { "bot.id": "b1", "bot.name": "Vigia" } } as Task;
  const action = { id: "a1", task_id: bot.id, tool: "schedule_run", summary: "Rodar o agendamento da noite", arguments: {}, state: "pending", guarded: false, created_at: ts } as unknown as AssistantAction;
  const approvals = vi.spyOn(api, "approvals").mockResolvedValue([]);
  vi.spyOn(api, "assistantActions").mockResolvedValue([action]);
  const { client } = await open();
  await waitFor(() => expect(client.getQueryData(["approvals"])).toEqual([]));
  update(bot);
  approvals.mockResolvedValue([{ task: bot, actions: [action] }] as PendingApproval[]);
  bus("assistant_actions", { task_id: bot.id });
  let notice = await card("Vigia pede aprovação");
  const decide = vi.spyOn(api, "decideAssistantAction").mockRejectedValueOnce(new Error("Sem conexão"));
  fireEvent.click(notice.getByRole("button", { name: "Responder" }));
  fireEvent.click(await notice.findByRole("button", { name: /^Aprovar/ }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(bot.id, "a1", true));
  notice = await card("Vigia pede aprovação");
  expect(await notice.findByText("Sem conexão")).toBeTruthy();
  approvals.mockResolvedValue([]);
  bus("assistant_actions", { task_id: bot.id });
  await waitFor(() => expect(toast.toasts().some((one) => one.id === `task:${bot.id}`)).toBe(false));
});

const ACTION = { id: "a1", tool: "worktree_merge", summary: "Mesclar o trabalho de Login", arguments: {}, state: "pending", guarded: true, created_at: ts };
const helper = { ...running, title: "Assistente: login", meta: { "assistant.role": "conversation", "assistant.level": "ask" } } as Task;
/** A caixa do daemon: muda a lista e avisa pelo barramento, como ele. */
async function withRequests(path?: string) {
  let list: PendingApproval[] = [];
  const read = vi.spyOn(api, "approvals").mockImplementation(async () => list);
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  const view = await open(path);
  await waitFor(() => expect(view.client.getQueryData(["approvals"])).toEqual([]));
  const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 20)));
  const ask = async (task: Task, by: string, ...ids: string[]) => {
    list = ids.length ? [{ task, actions: ids.map((id) => ({ ...ACTION, id, task_id: by })) }] as unknown as PendingApproval[] : [];
    bus("assistant_actions", { task_id: by });
    await settle();
  };
  return { ...view, ask, read, settle };
}

test("o pedido do Assistente avisa uma vez, o fim do mesmo turno não avisa por cima, e respondido ele sai", async () => {
  const { ask } = await withRequests();
  const said = [vi.spyOn(toast, "info"), vi.spyOn(toast, "success")];
  const calls = () => said.reduce((sum, spy) => sum + spy.mock.calls.length, 0);
  update(helper);
  await ask(helper, helper.id, "a1");
  const notice = await card("Assistente pede aprovação");
  expect(notice.getByText("Mesclar o trabalho de Login")).toBeTruthy();
  await ask(helper, helper.id, "a1");
  update(done(helper, { summary: "Pedi a sua aprovação." }));
  await act(async () => {});
  expect(calls()).toBe(1);
  expect(notice.queryByText(/terminou/)).toBeNull();
  // Cada pedido avisa, também quando dois chegam juntos.
  await ask(helper, helper.id, "a1", "a2", "a3");
  expect(calls()).toBe(3);
  await ask(helper, helper.id);
  await waitFor(() => expect(shown()).toBe(0));
});

test("o fim que chega antes da lista dos pedidos espera por ela", async () => {
  const { ask, read, settle } = await withRequests();
  const success = vi.spyOn(toast, "success");
  update(helper);
  let release = () => {};
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const list = [{ task: helper, actions: [{ ...ACTION, task_id: helper.id }] }] as unknown as PendingApproval[];
  read.mockImplementation(async () => { await gate; return list; });
  bus("assistant_actions", { task_id: helper.id });
  update(done(helper));
  release();
  await settle();
  await card("Assistente pede aprovação");
  expect(success).not.toHaveBeenCalled();
  // No turno seguinte, com o pedido ainda aberto, a resposta avisa embaixo dele.
  read.mockImplementation(async () => list);
  update({ ...helper, turns: 2 });
  update(done(helper, { turns: 2 }));
  expect((await card("Assistente pede aprovação")).getByText(/^Assistente terminou\./)).toBeTruthy();
  await ask(helper, helper.id);
});

test("o pedido do @assistente avisa na conversa que o chamou, e quem a olha não recebe", async () => {
  const { ask, router } = await withRequests();
  const scoped = other(2).id;
  update(running);
  window.location.hash = `#/chat/${running.id}`;
  await ask(running, scoped, "a1");
  expect(shown()).toBe(0);
  window.location.hash = "";
  await ask(running, scoped, "a1", "a2");
  const notice = await card("Assistente pede aprovação");
  expect(shown()).toBe(1);
  fireEvent.click(notice.getByRole("button", { name: "Abrir conversa" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${running.id}`));
});

test("o pedido que apareceu com a conversa à vista avisa no fim do turno, se o usuário já saiu de lá", async () => {
  const { ask } = await withRequests();
  update(helper);
  window.location.hash = `#/chat/${helper.id}`;
  await ask(helper, helper.id, "a1");
  expect(shown()).toBe(0);
  window.location.hash = "";
  update(done(helper));
  await card("Assistente pede aprovação");
  expect(shown()).toBe(1);
  await ask(helper, helper.id);
});

test("com a opção desligada o pedido não avisa, e o fim do turno volta a avisar", async () => {
  settings({ notifyApproval: false });
  const { ask } = await withRequests();
  update(helper);
  await ask(helper, helper.id, "a1");
  expect(shown()).toBe(0);
  update(done(helper));
  await card("Assistente terminou");
});

test("o pedido que o Não perturbe calou avisa quando o turno acaba", async () => {
  const { ask } = await withRequests();
  update(helper);
  setDnd(Date.now() + 60_000);
  await ask(helper, helper.id, "a1");
  expect(shown()).toBe(0);
  setDnd(null);
  update(done(helper));
  await card("Assistente pede aprovação");
  expect(shown()).toBe(1);
});

test("no sistema, o que vem depois não esconde o pedido", async () => {
  settings({ notifyChannel: "system" });
  const sent = browserNotification();
  const { ask } = await withRequests();
  update(helper);
  await ask(helper, helper.id, "a1");
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]!.title).toBe("Assistente pede aprovação · loja");
  update(done(helper, { status: "failed", failure: "network" }));
  await waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]!.title).toBe("Assistente pede aprovação · loja");
  expect(sent[1]!.options.body).toMatch(/^Mesclar o trabalho de Login\nAssistente falhou\./);
  await ask(helper, helper.id);
  await waitFor(() => expect(sent[1]!.close).toHaveBeenCalled());
});

test("a pergunta no meio do turno traz o texto, responde no aviso e some quando o agent volta a andar", async () => {
  await open();
  const said = vi.spyOn(toast, "info");
  vi.mocked(api.recentEvents).mockResolvedValue([
    { task_id: running.id, seq: 1, ts, type: "user_message", text: "limpe" },
    { task_id: running.id, seq: 2, ts, type: "permission_request", request_id: "r1", tool: "AskUserQuestion", suggestions: [],
      input: { questions: [{ question: "Apago as imagens?", options: [{ label: "Sim" }, { label: "Não" }] }] } },
  ] as unknown as TaskEvent[]);
  update(running);
  const stopped = { ...running, waiting: "permission" } as Task;
  update(stopped);
  const notice = await card("Apago as imagens?");
  update({ ...stopped, turns: 2 });
  await act(async () => {});
  expect(said).toHaveBeenCalledTimes(1);
  fireEvent.click(notice.getByRole("button", { name: "Responder" }));
  expect(await notice.findByRole("radio", { name: "Sim" })).toBeTruthy();
  update(running);
  await waitFor(() => expect(shown()).toBe(0));
});

test("Não perturbe cala, e a pergunta que ficou aberta avisa quando o turno acaba", async () => {
  await open();
  update(running);
  setDnd(Date.now() + 60_000);
  update(asking(18));
  expect(shown()).toBe(0);
  setDnd(null);
  update({ ...asking(18), turns: 2 });
  expect(shown()).toBe(0);
  update(done(asking(18), { asking: true }));
  await card("Faxina perguntou");
});

test("quem já olha a conversa não recebe aviso, e as escolhas dos eventos valem", async () => {
  const { router } = await open(`/chat/${running.id}`);
  window.location.hash = `#/chat/${running.id}`;
  update(running);
  update(asking(18));
  expect(shown()).toBe(0);
  window.location.hash = "";
  void router;
  settings({ notifyApproval: false, notifyCompleted: false });
  const quiet = other(2);
  update(quiet);
  update({ ...quiet, questions: [question(1)] });
  update({ ...other(3) });
  update(done(other(3)));
  expect(shown()).toBe(0);
});

/** A notificação do navegador, com o que o app fez com ela. */
function browserNotification() {
  const sent: { title: string; options: NotificationOptions; onclick?: () => void; close: ReturnType<typeof vi.fn> }[] = [];
  vi.stubGlobal("Notification", class {
    static permission = "granted";
    onclick?: () => void;
    close = vi.fn();
    constructor(public title: string, public options: NotificationOptions) { sent.push(this); }
  });
  return sent;
}

test("no navegador, o clique na notificação do sistema traz a janela e abre a conversa; respondida, ela fecha", async () => {
  settings({ notifyChannel: "both" });
  vi.mocked(document.hasFocus).mockReturnValue(false);
  const sent = browserNotification();
  const focus = vi.spyOn(window, "focus").mockImplementation(() => {});
  const { router } = await open();
  update(running);
  update(asking(18));
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]).toMatchObject({ title: "Faxina perguntou · pergunta #18", options: { body: "Qual caminho sigo no passo 18?", tag: `task:${running.id}` } });
  expect(shown()).toBe(0);
  act(() => sent[0]!.onclick!());
  expect(focus).toHaveBeenCalled();
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${running.id}`));
  update(asking(18, 19));
  await waitFor(() => expect(sent).toHaveLength(2));
  update(running);
  expect(sent[1]!.close).toHaveBeenCalled();
});

test("duas janelas no navegador: só uma mostra a notificação do sistema", async () => {
  settings({ notifyChannel: "both" });
  vi.mocked(document.hasFocus).mockReturnValue(false);
  const sent = browserNotification();
  // Outra janela já ficou com este aviso.
  const request = vi.fn(async (_name: string, _options: object, run: (lock: null) => unknown) => run(null));
  Object.defineProperty(navigator, "locks", { value: { request }, configurable: true });
  await open();
  update(running);
  update(asking(18));
  await waitFor(() => expect(request).toHaveBeenCalledWith(`av-notice:question:${running.id}:18`, { ifAvailable: true }, expect.any(Function)));
  await act(async () => {});
  expect(sent).toHaveLength(0);
  Reflect.deleteProperty(navigator, "locks");
});

test.each([
  ["interpreta marcação", true, "Use Vec&lt;String&gt; se a &lt; b &amp;&amp; c, veja &lt;b&gt;isto&lt;/b&gt;"],
  ["mostra o texto como veio", false, "Use Vec<String> se a < b && c, veja <b>isto</b>"],
])("no app desktop, com um servidor que %s, o corpo chega legível", async (_name, markup, body) => {
  settings({ notifyChannel: "system" });
  const invoke = vi.fn(async (command: string) => (command === "notice_markup" ? markup : command === "daemon_embedded" ? false : null));
  vi.stubGlobal("Notification", class { static permission = "granted"; });
  vi.stubGlobal("__TAURI__", { core: { invoke, addPluginListener: async () => ({ unregister: async () => {} }) } });
  await open();
  update(running);
  update(done(running, { summary: "Use Vec<String> se a < b && c, veja <b>isto</b>" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("plugin:notification|notify", { options: expect.objectContaining({ body }) }));
});

test("no app desktop, o clique mostra a janela e abre a tela do aviso, também depois de recarregar", async () => {
  settings({ notifyChannel: "system" });
  let tap: ((payload: unknown) => void) | undefined;
  const invoke = vi.fn(async (command: string) => (command === "daemon_embedded" ? false : null));
  const addPluginListener = vi.fn(async (_plugin: string, _event: string, handler: (payload: unknown) => void) => {
    tap = handler;
    return { unregister: async () => {} };
  });
  vi.stubGlobal("Notification", class { static permission = "granted"; });
  vi.stubGlobal("__TAURI__", { core: { invoke, addPluginListener } });
  const { router } = await open();
  expect(addPluginListener).toHaveBeenCalledWith("notification", "actionPerformed", expect.any(Function));
  update(running);
  update(asking(18));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("plugin:notification|notify", expect.anything()));
  const { options } = (invoke.mock.calls as unknown as [string, { options: { id: number; title: string; extra: object } }][]).find(([command]) => command.endsWith("|notify"))![1];
  expect(options.title).toBe("Faxina perguntou · pergunta #18");
  expect(Number.isInteger(options.id) && Math.abs(options.id) <= 2 ** 31).toBe(true);
  // O destino volta com o clique: nada fica só na memória da página.
  act(() => tap!({ actionId: "tap", notification: JSON.parse(JSON.stringify(options)) }));
  expect(invoke).toHaveBeenCalledWith("show_window");
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${running.id}`));
  update(running);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("close_notice", { id: options.id }));
});
