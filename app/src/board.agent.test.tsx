import { visibleControl } from "@/test/visible-controls";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { toast } from "@ui-sdk/react/toast";
import { setProjectScope } from "@/lib/workspaces";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type PlannedWorkItem, type Project, type Task, type TaskCounts, type TaskFilter, type TaskWorktree, type UsageRow } from "@/api";
import { projectOf } from "@/lib/projects";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const now = new Date().toISOString();

function makeTask(id: string, status: Task["status"], extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id,
    agent: "claude_code",
    prompt: `prompt de ${id}`,
    cwd: project.path,
    role: id,
    model: null,
    autonomy: "read_only",
    status,
    created_at: now,
    started_at: now,
    finished_at: status === "running" || status === "queued" ? null : now,
    exit_code: null,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const running = makeTask("migrador", "running");
const failed = makeTask("testador", "failed", { summary: "os testes quebraram", failure: "rate_limit" });
const completed = makeTask("revisor", "completed", { summary: "tudo certo", cost_usd: 0.5 });
const retriedFailure = makeTask("antiga", "failed");
const retry = makeTask("refeita", "completed", { retry_of: retriedFailure.id, cost_usd: 0.25 });
const outside = makeTask("avulsa", "completed", { cwd: "/outra-pasta" });
const worktree: TaskWorktree = {
  repo: project.path,
  name: "av-12345678",
  path: "/dados/wt/av-12345678",
  dir: "/dados/wt/av-12345678",
  branch: "av/12345678",
  base: "abc",
  commit: null,
  state: "active",
};
const isolated = makeTask("isolada", "review", {
  agent: "codex",
  model: "gpt-6",
  effort: "high",
  isolated: true,
  worktree,
  summary: "troquei o título",
  turns: 3,
});
const initialTasks = [running, failed, completed, retriedFailure, retry, outside, isolated];
let tasks = initialTasks;

// O daemon de mentira aplica os mesmos filtros que o de verdade.
function matches(task: Task, filter: TaskFilter) {
  if (filter.status && task.status !== filter.status) return false;
  if (filter.chat === true ? !task.chat : !filter.chat && task.chat) return false;
  if (filter.roots !== undefined && !task.parent_id !== filter.roots) return false;
  if (filter.agent && task.agent !== filter.agent) return false;
  if (filter.project) {
    const owner = projectOf(task.cwd, [project]);
    if (filter.project === "none" ? owner : owner?.id !== filter.project) return false;
  }
  if (filter.q && !`${task.prompt} ${task.role}`.toLowerCase().includes(filter.q.toLowerCase())) return false;
  return true;
}

// Sem filtro (cabeçalho e visão geral) responde números fixos, com tarefas além das carregadas.
const fixedCounts: TaskCounts = { ...taskCountsDefaults, queued: 2, running: 1, completed: 8, failed: 2, review: 1 };
function counts(filter?: TaskFilter): Promise<TaskCounts> {
  // O cabeçalho pede as principais (`roots`) com os chats, sem nenhum outro recorte.
  const { roots: _, chat: _chat, chat_kind: _kind, ...rest } = filter ?? {};
  if (Object.values(rest).every((value) => value === undefined)) return Promise.resolve(fixedCounts);
  filter = filter!;
  const shown = tasks.filter((task) => matches(task, filter));
  const n = (status: Task["status"]) => shown.filter((task) => task.status === status).length;
  return Promise.resolve({
    queued: n("queued"),
    running: n("running"),
    completed: n("completed") + (filter.project ? 0 : 6),
    failed: n("failed"),
    cancelled: n("cancelled"),
    waiting: n("waiting"),
    blocked: n("blocked"),
    review: n("review"),
  });
}

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", path: null, available: false },
];

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    socket = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

let socket: FakeSocket;
let approve = false;

// Uso das tarefas por dia local, como `GET /stats/usage` devolve: o custo de hoje sai daqui, não das tarefas.
const day = (offset: number) => {
  const d = new Date();
  d.setDate(d.getDate() + offset);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
const usageRow = (offset: number, tasks: number, cost_usd: number): UsageRow => ({
  ...usageRowDefaults, day: day(offset), agent: "claude_code", model: "opus", cwd: project.path, tasks, failed: 0, cost_usd, duration_s: 0,
});
const initialUsage = [usageRow(-1, 3, 9), usageRow(0, 2, 0.75)];
let usageRows = initialUsage;
const agent = createAgent({ allow: (step) => !step.confirm || approve });

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  approve = false;
  tasks = initialTasks;
  usageRows = initialUsage;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "dashboardTasks").mockImplementation(() => api.tasks());
  vi.spyOn(api, "tasks").mockImplementation((_limit, _before, filter = {}) =>
    Promise.resolve(tasks.filter((task) => matches(task, filter))),
  );
  vi.spyOn(api, "taskCounts").mockImplementation(counts);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "taskReview").mockResolvedValue({
    files: [],
    omitted: 2,
    additions: 12,
    deletions: 4,
    target_branch: "main",
  });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [], executions: [], links: [] });
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockImplementation(async (_days, source = "tasks") => (source === "tasks" ? usageRows : []));
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

const visible = () => agent.snapshot().filter(visibleControl);

test("a tela inicial reúne o que está rodando e o que precisa de atenção", async () => {
  const router = renderApp("/");
  await screen.findByRole("heading", { name: "Visão geral" });
  await screen.findByText("conectado");

  expect(screen.queryByRole("region", { name: "Resumo" })).toBeNull();
  const active = within(screen.getByRole("region", { name: "Agora" }));
  expect(active.getByRole("link", { name: "Abrir migrador" })).toBeTruthy();
  // O botão de parar usa o ícone de parar, não um quadrado vazio que parece caixa de seleção.
  const stop = active.getByRole("button", { name: "Cancelar migrador" });
  expect(stop.querySelector("svg.lucide-circle-stop")).toBeTruthy();
  expect(stop.querySelector("svg.lucide-square")).toBeNull();

  const attention = active;
  // A falha não reenviada e a concluída com a worktree aberta, à espera de revisão.
  expect(attention.getAllByRole("listitem")).toHaveLength(3);
  expect(attention.getByText("Limite de uso atingido. os testes quebraram")).toBeTruthy();
  expect(attention.getByRole("button", { name: "Revisar mudanças de isolada" })).toBeTruthy();
  expect(attention.queryByText("antiga")).toBeNull();

  const recent = within(screen.getByRole("region", { name: "Concluídas recentemente" }));
  expect(recent.getAllByRole("listitem")).toHaveLength(3);
  expect(recent.queryByText("isolada")).toBeNull();

  const cli = within(screen.getByRole("region", { name: "Agents" }));
  expect(cli.getByText("instalado")).toBeTruthy();
  expect(cli.getByText("não encontrado (codex)")).toBeTruthy();

  fireEvent.click(recent.getByRole("link", { name: "Ver todas" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks"));
});

test("o custo de hoje conta o consumo de hoje, mesmo de tarefa criada ontem, e acompanha a conversa ao vivo", async () => {
  // Criada ontem e retomada hoje: antes ficava fora do custo de hoje porque só valia a data de criação.
  const yesterday = new Date(Date.now() - 86_400_000).toISOString();
  const resumed = makeTask("retomada", "running", { created_at: yesterday, started_at: yesterday, cost_usd: 2 });
  tasks = [...initialTasks, resumed];
  renderApp("/");
  fireEvent.click(await screen.findByRole("button", { name: /item rodando|itens rodando/ }));
  await screen.findByText(/0,75/, { selector: "span[title]" });
  await screen.findByText("conectado");
  // Só a consulta do dia (o desempenho dos agents também relê o uso das tarefas, com outro período).
  const calls = () => vi.mocked(api.usage).mock.calls.filter(([days, source]) => days === 1 && (!source || source === "tasks")).length;
  const before = calls();

  // Um evento que não muda o custo (por exemplo, o título) não relê o uso.
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: { ...resumed, title: "renomeada" } }) }));
  // O turno de hoje grava US$ 1 de uso e o daemon publica a tarefa com o custo novo.
  usageRows = [...initialUsage, usageRow(0, 1, 1)];
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: { ...resumed, title: "renomeada", cost_usd: 3 } }) }));
  await screen.findByText(/1,75/, { selector: "span[title]" });
  expect(calls()).toBe(before + 1);
});

test("um agent reenvia uma falha pela tela inicial e só cancela com aprovação", async () => {
  renderApp("/");
  await screen.findByRole("heading", { name: "Visão geral" });
  await screen.findByText("conectado");

  const components = visible();
  for (const entry of components) {
    expect(entry.label, `${entry.component} ${entry.ref} sem nome`).toBeTruthy();
  }
  const labels = components.map((entry) => entry.label);
  for (const label of ["Início", "Quadro", "Ver tudo no quadro", "Cancelar migrador", "Reenviar testador"]) {
    expect(labels, `${label} não aparece para o agent`).toContain(label);
  }
  expect(screen.getByRole("link", { name: "Início" }).getAttribute("aria-current")).toBe("page");
  expect(screen.getByRole("link", { name: "Quadro" }).getAttribute("aria-current")).toBeNull();

  const retried = vi.spyOn(api, "retry").mockResolvedValue(makeTask("nova", "queued", { retry_of: failed.id }));
  const again = await agent.act({ steps: [{ ref: "Reenviar testador", action: "press" }] });
  expect(again.ok, again.error?.message).toBe(true);
  await waitFor(() => expect(retried).toHaveBeenCalledWith(failed.id));

  const cancelled = vi.spyOn(api, "cancel").mockResolvedValue();
  const cancel = { steps: [{ ref: "Cancelar migrador", action: "press" }] };
  expect((await agent.act(cancel)).ok).toBe(false);
  expect(cancelled).not.toHaveBeenCalled();
  approve = true;
  const result = await agent.act(cancel);
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(cancelled).toHaveBeenCalledWith(running.id));
});

const column = (name: string) => within(screen.getByRole("rowgroup", { name }));
const rows = (name: string) =>
  [...(screen.queryByRole("rowgroup", { name })?.querySelectorAll<HTMLElement>("[data-task-row]") ?? [])];
const rowOf = (title: string) => screen.getByRole("link", { name: title }).closest<HTMLElement>("[data-task-row]")!;
const lastFilter = () => vi.mocked(api.tasks).mock.calls.at(-1)?.[2] ?? {};

async function openBoard(path = "/board?view=executions") {
  const router = renderApp(path);
  await screen.findByRole("heading", { name: "Quadro" });
  await screen.findByText("conectado");
  await waitFor(() => expect(rows("Rodando")).toHaveLength(1));
  return router;
}

test("o quadro separa Para revisar e pede cada coluna filtrada ao daemon", async () => {
  const router = await openBoard();
  // Na ordem da tela, e só com os estados que têm execuções.
  const groups = screen.getAllByRole("rowgroup").map((g) => g.getAttribute("aria-label")).filter(Boolean);
  expect(groups).toEqual(["Rodando", "Para revisar", "Falhou", "Concluída"]);
  expect(column("Rodando").getByRole("link", { name: "migrador" })).toBeTruthy();
  expect(rows("Para revisar")).toHaveLength(1);
  expect(column("Para revisar").getByRole("link", { name: "isolada" })).toBeTruthy();
  expect(rows("Falhou")).toHaveLength(2);
  expect(column("Falhou").getByText("Limite de uso atingido.")).toBeTruthy();
  expect(rows("Concluída")).toHaveLength(3);
  expect(column("Concluída").queryByRole("link", { name: "isolada" })).toBeNull();
  expect(rows("Na fila")).toHaveLength(0);
  expect(rows("Cancelada")).toHaveLength(0);
  // As concluídas antigas ficam no daemon até pedir mais.
  expect(column("Concluída").getByText("3 de 9")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Quadro" }).getAttribute("aria-current")).toBe("page");

  // Só as consultas do quadro; a barra lateral lista sem filtro.
  const calls = vi.mocked(api.tasks).mock.calls.map(([, , filter]) => filter).filter((filter) => filter?.status);
  expect(calls).toContainEqual(expect.objectContaining({ status: "review" }));
  expect(calls).toContainEqual(expect.objectContaining({ status: "completed" }));
  // O padrão é a última semana.
  expect(calls.every((filter) => typeof filter?.since === "string")).toBe(true);

  // Trocar o projeto muda de rota e remonta o quadro: o agent confere o seletor antigo e não vê a
  // troca, então quem confirma é a rota.
  await agent.act({ steps: [{ ref: "Mostrar tarefas de", action: "setValue", args: ["p1"] }] });
  await waitFor(() => expect(router.state.location.pathname).toBe("/board/p1"));
  await waitFor(() => expect(rows("Concluída")).toHaveLength(2));
  expect(lastFilter()).toMatchObject({ project: "p1" });
  expect(column("Concluída").queryByRole("link", { name: "avulsa" })).toBeNull();
  expect(column("Concluída").getByText("2")).toBeTruthy();
  expect(screen.queryByRole("columnheader", { name: "Projeto" })).toBeNull();

  fireEvent.click(column("Concluída").getByRole("link", { name: "revisor" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${completed.id}`));
});

test("busca, agent e período vão para o daemon", async () => {
  await openBoard();

  fireEvent.input(screen.getByRole("textbox", { name: "Buscar tarefas" }), { target: { value: "REVISOR" } });
  await waitFor(() => expect(rows("Concluída")).toHaveLength(1));
  expect(lastFilter()).toMatchObject({ q: "REVISOR" });
  fireEvent.click(screen.getByRole("button", { name: "Limpar busca" }));
  await waitFor(() => expect(rows("Concluída")).toHaveLength(3));

  const byAgent = await agent.act({ steps: [{ ref: "Agent", action: "setValue", args: ["codex"] }] });
  expect(byAgent.ok, byAgent.error?.message).toBe(true);
  await waitFor(() => expect(rows("Rodando")).toHaveLength(0));
  expect(rows("Para revisar")).toHaveLength(1);
  expect(lastFilter()).toMatchObject({ agent: "codex" });

  const period = await agent.act({ steps: [{ ref: "Período", action: "setValue", args: ["all"] }] });
  expect(period.ok, period.error?.message).toBe(true);
  await waitFor(() => expect(lastFilter().since).toBeUndefined());
  expect(JSON.parse(localStorage.getItem("av.board")!)).toMatchObject({ agent: "codex", period: "all" });
});

test("a linha e os detalhes mostram modelo, worktree, diff, turnos e a atividade de quem está rodando", async () => {
  vi.mocked(api.recentEvents).mockImplementation((id) =>
    Promise.resolve(
      id === running.id
        ? [
            { task_id: id, seq: 1, ts: now, type: "user_message", text: "migre" },
            { task_id: id, seq: 2, ts: now, type: "tool_call", id: "a", name: "Bash", input: { command: "pnpm test" } },
          ]
        : [],
    ),
  );
  await openBoard();
  const live = column("Rodando");
  await live.findByText("Bash · pnpm test");
  expect(api.recentEvents).toHaveBeenCalledTimes(1);

  // O WebSocket atualiza a atividade sem nova consulta.
  act(() =>
    socket.onmessage?.({
      data: JSON.stringify({
        kind: "task_event",
        data: { task_id: running.id, seq: 3, ts: now, type: "message", text: "Migração pronta.\nDetalhes" },
      }),
    }),
  );
  await live.findByText("Migração pronta.");

  const review = within(rows("Para revisar")[0]!);
  expect(review.getByText("gpt-6 · high")).toBeTruthy();
  expect(review.getByText("troquei o título")).toBeTruthy();
  expect(review.getByText("3 mensagens enviadas")).toBeTruthy();
  expect(await review.findByText("2 arquivos")).toBeTruthy();
  expect(review.getByText("+12")).toBeTruthy();
  expect(within(rows("Falhou")[0]!).getByText("os testes quebraram")).toBeTruthy();

  // O que a linha abrevia fica nos detalhes.
  const toggle = review.getByRole("button", { name: "Detalhes de isolada" });
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(toggle);
  const details = within(column("Para revisar").getByRole("cell", { name: "Detalhes de isolada" }));
  expect(details.getByText("av/12345678")).toBeTruthy();
  expect(details.getByText("prompt de isolada")).toBeTruthy();
  expect(details.getByText("projeto")).toBeTruthy();
});

test("a linha de quem delegou mostra o custo e o progresso da árvore, e a sozinha só busca ao passar o mouse", async () => {
  const planner = makeTask("planejador", "completed", { cost_usd: 0.4 });
  const sub = (id: string, status: Task["status"], cost_usd: number | null) =>
    makeTask(id, status, { root_id: planner.id, parent_id: planner.id, cost_usd });
  const subtasks = [sub("parte-a", "completed", 0.1), sub("parte-b", "completed", 0.2), sub("parte-c", "failed", null)];
  const alone = makeTask("sozinha", "completed");
  tasks = [...initialTasks, planner, ...subtasks, alone];
  const tree = vi
    .spyOn(api, "taskTree")
    .mockImplementation((id) => Promise.resolve(id === planner.id ? [planner, ...subtasks] : [alone]));
  await openBoard();

  const row = () => rowOf("planejador");
  const line = await within(row()).findByRole("button", { name: /2\/3 subtarefas concluídas/ });
  expect(line.textContent).toMatch(/Árvore US\$\s?0,7/);
  const bar = within(row()).getByRole("progressbar", { name: "Subtarefas concluídas" });
  expect(bar.getAttribute("aria-valuenow")).toBe("2");
  expect(bar.getAttribute("aria-valuemax")).toBe("3");
  expect(
    within(row()).getByText("Rodando 0 · Concluídas 2 · Falhas 1 · Canceladas 0", { ignore: false }),
  ).toBeTruthy();
  // Subtarefas não mostram a linha, e a raiz sem subtarefas carregadas ainda não buscou nada.
  expect(tree.mock.calls.map(([id]) => id)).toEqual([planner.id]);

  const lone = rowOf("sozinha");
  fireEvent.pointerEnter(lone);
  await waitFor(() => expect(tree).toHaveBeenCalledWith(alone.id));
  expect(within(lone).queryByRole("progressbar")).toBeNull();
});

test("com a preferência desligada, o quadro não busca a árvore", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", boardTreeCost: false, boardSubtasks: true }));
  const planner = makeTask("planejador", "completed", { cost_usd: 0.4 });
  tasks = [...initialTasks, planner, makeTask("parte-a", "completed", { root_id: planner.id, parent_id: planner.id })];
  const tree = vi.spyOn(api, "taskTree").mockResolvedValue([]);
  await openBoard();
  const row = rowOf("planejador");
  fireEvent.pointerEnter(row);
  expect(within(row).queryByRole("progressbar")).toBeNull();
  expect(tree).not.toHaveBeenCalled();
});

test("por padrão as subtarefas ficam na linha da mãe, com chips, contagem e lista que abre", async () => {
  const planner = makeTask("planejador", "completed");
  const subA = makeTask("parte-a", "completed", { agent: "codex", root_id: planner.id, parent_id: planner.id });
  const subB = makeTask("parte-b", "running", { agent: "omp", root_id: planner.id, parent_id: planner.id });
  tasks = [...initialTasks, planner, subA, subB];
  vi.spyOn(api, "taskTree").mockResolvedValue([planner, subA, subB]);
  const router = await openBoard();

  // As colunas pedem só as principais; a mãe descobre as subtarefas pela consulta à parte.
  const filters = vi.mocked(api.tasks).mock.calls.map(([, , filter]) => filter);
  expect(filters.filter((f) => f?.status).every((f) => f?.roots === true)).toBe(true);
  expect(filters).toContainEqual({ roots: false, chat: "all", chat_kind: "panel" });
  expect(screen.queryByRole("rowgroup", { name: "Rodando" })?.textContent).not.toContain("parte-b");
  expect(column("Concluída").queryByRole("link", { name: "parte-a" })).toBeNull();

  const row = () => rowOf("planejador");
  const toggle = await within(row()).findByRole("button", { name: "2 subtarefas (concluídas: 1)" });
  expect(toggle.textContent).toContain("Codex");
  expect(toggle.textContent).toContain("1/2 subtarefas concluídas");
  expect(within(row()).queryByRole("list", { name: "Subtarefas" })).toBeNull();

  fireEvent.click(toggle);
  const list = await within(row()).findByRole("list", { name: "Subtarefas" });
  expect(within(list).getAllByRole("link").map((l) => l.textContent)).toEqual(["parte-a", "parte-b"]);
  fireEvent.click(within(list).getByRole("link", { name: "parte-b" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${subB.id}`));
});

test("com a preferência ligada, as subtarefas voltam a ser linhas próprias", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", boardSubtasks: true }));
  const planner = makeTask("planejador", "completed");
  const subA = makeTask("parte-a", "completed", { root_id: planner.id, parent_id: planner.id });
  tasks = [...initialTasks, planner, subA];
  vi.spyOn(api, "taskTree").mockResolvedValue([planner, subA]);
  await openBoard();
  expect(await column("Concluída").findByRole("link", { name: "parte-a" })).toBeTruthy();
  // As listas de conversas pedem `roots` à parte; as do quadro, não.
  expect(vi.mocked(api.tasks).mock.calls.some(([, , filter]) => filter?.roots !== undefined && filter.chat !== true)).toBe(false);
  expect(within(rowOf("planejador"))
    .queryByRole("button", { name: /subtarefas? \(concluídas/ })).toBeNull();
});

test("o chat entra no quadro com a marca dele e abre na tela de chat", async () => {
  tasks = [...initialTasks, makeTask("conversa", "completed", { chat: true })];
  const router = await openBoard();
  const row = rowOf("conversa");
  expect(within(row).getByText("Chat:")).toBeTruthy();
  expect(within(rowOf("revisor")).queryByText("Chat:")).toBeNull();
  fireEvent.click(within(row).getByRole("link", { name: "conversa" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/chat/conversa"));
});

test("com a opção desligada, o quadro e as contagens ficam só com tarefas", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", countChats: false }));
  tasks = [...initialTasks, makeTask("conversa", "completed", { chat: true })];
  await openBoard();
  expect(column("Concluída").getByRole("link", { name: "revisor" })).toBeTruthy();
  expect(column("Concluída").queryByRole("link", { name: "conversa" })).toBeNull();
  const board = vi.mocked(api.tasks).mock.calls.map(([, , filter]) => filter).filter((filter) => filter?.status);
  expect(board.length).toBeGreaterThan(0);
  expect(board.every((filter) => filter?.chat === undefined)).toBe(true);
  // O selo da Revisão conta o que a janela dela mostra, com os chats.
  expect(api.taskCounts).toHaveBeenCalledWith({ roots: true });
});

test("uma tarefa que termina muda de grupo pelo WebSocket", async () => {
  await openBoard();
  const done = { ...running, status: "completed" as const, finished_at: new Date().toISOString() };
  tasks = tasks.map((task) => (task.id === running.id ? done : task));
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: done }) }));
  await waitFor(() => expect(rows("Rodando")).toHaveLength(0));
  await waitFor(() => expect(column("Concluída").getByRole("link", { name: "migrador" })).toBeTruthy());

  // Mesclar tira a linha de Para revisar.
  const merged = { ...isolated, status: "completed" as const, worktree: { ...worktree, state: "merged" as const } };
  tasks = tasks.map((task) => (task.id === isolated.id ? merged : task));
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: merged }) }));
  await waitFor(() => expect(rows("Para revisar")).toHaveLength(0));
  await waitFor(() => expect(column("Concluída").getByRole("link", { name: "isolada" })).toBeTruthy());
});

test("aguardando subtarefas e entrega retida têm grupo próprio e só oferecem cancelar", async () => {
  tasks = [...initialTasks, makeTask("esperando", "waiting"), makeTask("retida", "blocked")];
  await openBoard();
  await waitFor(() => expect(column("Aguardando subtarefas").getByRole("link", { name: "esperando" })).toBeTruthy());
  expect(column("Entrega retida").getByRole("link", { name: "retida" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Ações de esperando" }));
  expect(await screen.findByRole("menuitem", { name: "Cancelar" })).toBeTruthy();
  expect(screen.queryByRole("menuitem", { name: "Reenviar como nova" })).toBeNull();
  expect(screen.queryByRole("menuitem", { name: "Mesclar" })).toBeNull();
});

test("o menu da linha reenvia, mescla com aprovação e cancela as ativas só com aprovação", async () => {
  await openBoard();

  for (const entry of visible()) {
    expect(entry.label, `${entry.component} ${entry.ref} sem nome`).toBeTruthy();
  }

  const retried = vi.spyOn(api, "retry").mockResolvedValue(makeTask("nova", "queued", { retry_of: failed.id }));
  fireEvent.click(screen.getByRole("button", { name: "Ações de testador" }));
  expect(screen.queryByRole("menuitem", { name: "Cancelar" })).toBeNull();
  fireEvent.click(await screen.findByRole("menuitem", { name: "Reenviar como nova" }));
  await waitFor(() => expect(retried).toHaveBeenCalledWith(failed.id));

  const merged = vi.spyOn(api, "mergeWorktree").mockResolvedValue({ ...isolated, status: "completed", worktree: { ...worktree, state: "merged" } });
  const merge = { steps: [{ ref: "Ações de isolada", action: "press", args: ["Mesclar"] }] };
  expect((await agent.act(merge)).ok).toBe(false);
  expect(merged).not.toHaveBeenCalled();

  const cancelled = vi.spyOn(api, "cancel").mockResolvedValue();
  const cancel = { steps: [{ ref: "Ações de migrador", action: "press", args: ["Cancelar"] }] };
  expect((await agent.act(cancel)).ok).toBe(false);
  expect(cancelled).not.toHaveBeenCalled();
  approve = true;
  const result = await agent.act(cancel);
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(cancelled).toHaveBeenCalledWith(running.id));
  const mergeResult = await agent.act(merge);
  expect(mergeResult.ok, mergeResult.error?.message).toBe(true);
  await waitFor(() => expect(merged).toHaveBeenCalledWith(isolated.id));
});

test("o menu abre a revisão da worktree pelo quadro", async () => {
  await openBoard();
  fireEvent.click(screen.getByRole("button", { name: "Ações de isolada" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Revisar mudanças" }));
  const dialog = await screen.findByRole("dialog", { name: "Mudanças desta tarefa" });
  expect(within(dialog).getByText(/av\/12345678/)).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Mudanças desta tarefa" })).toBeNull());
});

test("o escopo fora dos projetos mantém a faixa avulsa ao agrupar por projeto", async () => {
  setProjectScope("none");
  try {
    localStorage.setItem("av.board", JSON.stringify({ groupBy: "project" }));
    renderApp("/board?view=executions");
    await screen.findByRole("button", { name: /Fora de projetos/ });
    await screen.findByRole("link", { name: "avulsa" });
    expect(screen.queryByRole("button", { name: /^projeto/ })).toBeNull();
  } finally {
    setProjectScope("all");
  }
});

test("grupos recolhem e a lista agrupa por projeto", async () => {
  await openBoard();
  fireEvent.click(screen.getByRole("button", { name: "Recolher Concluída" }));
  await waitFor(() => expect(rows("Concluída")).toHaveLength(0));
  expect(column("Concluída").getByText("9")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Expandir Concluída" }).getAttribute("aria-expanded")).toBe("false");
  expect(JSON.parse(localStorage.getItem("av.board")!).collapsed).toEqual(["completed"]);
  fireEvent.click(screen.getByRole("button", { name: "Expandir Concluída" }));

  const grouped = await agent.act({ steps: [{ ref: "Agrupar", action: "setValue", args: ["project"] }] });
  expect(grouped.ok, grouped.error?.message).toBe(true);
  const lane = await screen.findByRole("button", { name: /^projeto/ });
  expect(lane.getAttribute("aria-expanded")).toBe("true");
  const loose = await screen.findByRole("button", { name: /Fora de projetos/ });
  await waitFor(() => expect(screen.getAllByRole("table")).toHaveLength(2));
  const boards = screen.getAllByRole("table");
  await waitFor(() => expect(within(boards[1]!).getByRole("link", { name: "avulsa" })).toBeTruthy());
  expect(within(boards[0]!).queryByRole("link", { name: "avulsa" })).toBeNull();

  fireEvent.click(loose);
  await waitFor(() => expect(screen.getAllByRole("table")).toHaveLength(1));
  expect(JSON.parse(localStorage.getItem("av.board")!)).toMatchObject({ groupBy: "project", closedLanes: ["none"] });
});

test("as preferências gravadas são validadas e os campos que morreram saem", async () => {
  localStorage.setItem(
    "av.board",
    JSON.stringify({ period: "sempre", agent: "x", groupBy: "project", collapsed: ["failed", "y"], closedLanes: ["none", 3], items: true, content: "planned" }),
  );
  renderApp("/board?view=executions");
  await screen.findByRole("button", { name: /Fora de projetos/ });
  await waitFor(() =>
    expect(JSON.parse(localStorage.getItem("av.board")!)).toEqual({
      period: "week", groupBy: "project", collapsed: ["failed"], closedLanes: ["none"],
    }),
  );
});

test("o quadro agrupa por etiqueta, repete a tarefa em cada etiqueta e junta as sem etiqueta", async () => {
  tasks = initialTasks.map((task) =>
    task.id === failed.id ? { ...task, labels: ["ui", "bug"] } : task.id === completed.id ? { ...task, labels: ["bug"] } : task,
  );
  await openBoard();
  const grouped = await agent.act({ steps: [{ ref: "Agrupar", action: "setValue", args: ["label"] }] });
  expect(grouped.ok, grouped.error?.message).toBe(true);

  await screen.findByRole("button", { name: /^Sem etiqueta/ });
  const lanes = screen.getAllByRole("table");
  expect(lanes).toHaveLength(3);
  const [bug, ui, none] = lanes.map((lane) => within(lane));
  expect(screen.getByRole("button", { name: /^bug/ })).toBeTruthy();
  expect(screen.getByRole("button", { name: /^ui/ })).toBeTruthy();
  expect(bug!.getByRole("link", { name: "testador" })).toBeTruthy();
  expect(bug!.getByRole("link", { name: "revisor" })).toBeTruthy();
  expect(bug!.queryByRole("link", { name: "migrador" })).toBeNull();
  expect(ui!.getByRole("link", { name: "testador" })).toBeTruthy();
  expect(ui!.getAllByRole("link")).toHaveLength(1);
  expect(none!.getByRole("link", { name: "migrador" })).toBeTruthy();
  expect(none!.queryByRole("link", { name: "testador" })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.board")!)).toMatchObject({ groupBy: "label" });

  fireEvent.click(screen.getByRole("button", { name: /^ui/ }));
  await waitFor(() => expect(screen.getAllByRole("table")).toHaveLength(2));
  expect(JSON.parse(localStorage.getItem("av.board")!).closedLanes).toEqual(["label:ui"]);
});

const press = (key: string) => fireEvent.keyDown(document.activeElement ?? document.body, { key });
const focusedCard = () => document.activeElement?.closest("[data-task-row]");

test("o teclado anda pelas linhas, marca, limpa e abre a tarefa em foco", async () => {
  const router = await openBoard();
  press("j");
  expect(document.activeElement).toBe(column("Rodando").getByRole("link", { name: "migrador" }));
  expect(focusedCard()?.hasAttribute("data-cursor")).toBe(true);

  press("l");
  expect(document.activeElement).toBe(column("Para revisar").getByRole("link", { name: "isolada" }));
  press("ArrowRight");
  expect(document.activeElement).toBe(column("Falhou").getByRole("link", { name: "testador" }));
  // Para baixo, a lista é uma só: do fim de um grupo passa ao próximo.
  press("j");
  press("j");
  expect(document.activeElement).toBe(column("Concluída").getByRole("link", { name: "revisor" }));
  press("ArrowUp");
  expect(document.activeElement).toBe(column("Falhou").getByRole("link", { name: "antiga" }));
  press("h");
  expect(document.activeElement).toBe(column("Para revisar").getByRole("link", { name: "isolada" }));
  press("l");
  press("l");
  expect(document.activeElement).toBe(column("Concluída").getByRole("link", { name: "revisor" }));

  // x liga o modo de seleção e marca a linha em foco; de novo, desmarca.
  press("x");
  expect(await screen.findByRole("checkbox", { name: "Selecionar revisor" })).toBeTruthy();
  expect(screen.getByRole("checkbox", { name: "Selecionar revisor" }).getAttribute("aria-checked")).toBe("true");
  expect(bulkBar().getByText("1 selecionada")).toBeTruthy();
  press("j");
  press("x");
  expect(bulkBar().getByText("2 selecionadas")).toBeTruthy();
  press("x");
  expect(bulkBar().getByText("1 selecionada")).toBeTruthy();

  press("Escape");
  await waitFor(() => expect(screen.queryByRole("toolbar", { name: "Ações em massa" })).toBeNull());
  expect(document.querySelector("[data-cursor]")).toBeNull();

  // Texto digitado na busca não move o foco.
  const search = screen.getByRole("textbox", { name: "Buscar tarefas" });
  search.focus();
  press("j");
  expect(document.activeElement).toBe(search);
  search.blur();

  press("j");
  press("Enter");
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${running.id}`));
});

test("a ajuda lista as teclas do quadro, que não valem com um diálogo aberto", async () => {
  await openBoard();
  press("?");
  const help = within(await screen.findByRole("dialog", { name: "Atalhos de teclado" }));
  expect(help.getByText("No quadro")).toBeTruthy();
  expect(help.getByText("Próxima execução da lista")).toBeTruthy();
  // Com o diálogo aberto, o quadro não reage.
  press("j");
  expect(document.querySelector("[data-cursor]")).toBeNull();
});

test("com os atalhos desligados, j não move o foco no quadro", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", keyboardShortcuts: false }));
  await openBoard();
  press("j");
  expect(document.querySelector("[data-cursor]")).toBeNull();
  expect(document.activeElement).toBe(document.body);
});

const bulkBar = () => within(screen.getByRole("toolbar", { name: "Ações em massa" }));
const isDisabled = (el: HTMLElement) =>
  el.hasAttribute("disabled") || el.getAttribute("aria-disabled") === "true";

test("o modo de seleção reenvia várias tarefas com um só aviso e apaga só com aprovação", async () => {
  await openBoard();
  expect(screen.queryByRole("checkbox", { name: "Selecionar testador" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Selecionar" }));

  fireEvent.click(await screen.findByRole("button", { name: "Selecionar todas em Falhou" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar revisor" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar migrador" }));
  expect(screen.getByRole("checkbox", { name: "Selecionar testador" }).getAttribute("aria-checked")).toBe("true");
  expect(bulkBar().getByText("4 selecionadas")).toBeTruthy();
  expect(isDisabled(bulkBar().getByRole("button", { name: "Cancelar 1" }))).toBe(false);
  expect(isDisabled(bulkBar().getByRole("button", { name: "Mesclar 0" }))).toBe(true);
  expect(bulkBar().getByRole("button", { name: "Apagar 3" })).toBeTruthy();

  const success = vi.spyOn(toast, "success");
  const error = vi.spyOn(toast, "error");
  const retried = vi.spyOn(api, "retry").mockImplementation((id) =>
    id === retriedFailure.id
      ? Promise.reject(new Error("sem sessão"))
      : Promise.resolve(makeTask(`novo-${id}`, "queued", { retry_of: id })),
  );
  fireEvent.click(bulkBar().getByRole("button", { name: "Reenviar 3" }));
  await waitFor(() => expect(error).toHaveBeenCalledTimes(1));
  expect(retried).toHaveBeenCalledTimes(3);
  expect(retried).not.toHaveBeenCalledWith(running.id);
  expect(error).toHaveBeenCalledWith("2 reenviadas, 1 falhou", { description: "antiga: sem sessão" });
  expect(success).not.toHaveBeenCalled();
  // As que deram certo saem da seleção; a que falhou fica para tentar de novo.
  await waitFor(() => expect(bulkBar().getByText("2 selecionadas")).toBeTruthy());

  const deleted = vi.spyOn(api, "deleteTask").mockResolvedValue();
  const remove = { steps: [{ ref: "Ações em massa", action: "press", args: ["Apagar 1"] }] };
  const refused = await agent.act(remove);
  expect(refused.ok).toBe(false);
  expect(refused.error?.message).toMatch(/person/i);
  expect(deleted).not.toHaveBeenCalled();
  approve = true;
  const result = await agent.act(remove);
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(deleted).toHaveBeenCalledWith(retriedFailure.id));
  expect(success).toHaveBeenCalledWith("1 apagada");
  // A apagada some do quadro e da seleção, sem que o app mova linhas por conta própria.
  await waitFor(() => expect(bulkBar().getByText("1 selecionada")).toBeTruthy());

  fireEvent.keyDown(document, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("toolbar", { name: "Ações em massa" })).toBeNull());
  expect(screen.queryByRole("checkbox", { name: "Selecionar migrador" })).toBeNull();
});

test("Shift+clique seleciona um intervalo do grupo e Concluir sai do modo", async () => {
  await openBoard();
  fireEvent.click(screen.getByRole("button", { name: "Selecionar" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "Selecionar revisor" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar avulsa" }), { shiftKey: true });
  expect(bulkBar().getByText("3 selecionadas")).toBeTruthy();
  expect(screen.getByRole("checkbox", { name: "Selecionar refeita" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("button", { name: "Desmarcar todas em Concluída" })).toBeTruthy();

  fireEvent.click(bulkBar().getByRole("button", { name: "Limpar seleção" }));
  await waitFor(() => expect(screen.queryByRole("toolbar", { name: "Ações em massa" })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Concluir" }));
  expect(screen.queryByRole("checkbox", { name: "Selecionar revisor" })).toBeNull();
  expect(screen.getByRole("button", { name: "Selecionar" })).toBeTruthy();
});

test("mensagem em lote continua a conversa das tarefas paradas que podem seguir", async () => {
  tasks = initialTasks.map((t) => (t.id === failed.id ? { ...t, session_id: `s-${t.id}` } : t));
  await openBoard();
  fireEvent.click(screen.getByRole("button", { name: "Selecionar" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "Selecionar testador" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar revisor" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar migrador" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar antiga" }));
  // A que falhou antes de abrir a sessão entra; a que roda e a que concluiu sem sessão ficam de fora.
  const button = bulkBar().getByRole("button", { name: "Mensagem 2" });
  const send = vi.spyOn(api, "sendMessage").mockImplementation(async (id) => makeTask(id, "queued"));
  const success = vi.spyOn(toast, "success");
  fireEvent.click(button);
  await screen.findByRole("textbox", { name: "Mensagem para as tarefas selecionadas" });
  {
    const result = await agent.act({ steps: [{ ref: "Mensagem para as tarefas selecionadas", action: "setValue", args: ["rode os testes"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  expect(send).toHaveBeenCalledWith(failed.id, "rode os testes");
  expect(send).toHaveBeenCalledWith(retriedFailure.id, "rode os testes");
  await waitFor(() => expect(success).toHaveBeenCalledWith("2 tarefas continuaram"));
});

test("a ação principal de cada estado fica à vista", async () => {
  tasks = [...initialTasks, makeTask("cancelada", "cancelled"), makeTask("retida", "blocked")];
  const router = await openBoard();
  const cancelled = vi.spyOn(api, "cancel").mockResolvedValue();
  const merged = vi.spyOn(api, "mergeWorktree").mockResolvedValue(isolated);
  const retried = vi.spyOn(api, "retry").mockResolvedValue(makeTask("nova", "queued"));
  const press = (title: string, name: string) => fireEvent.click(within(rowOf(title)).getByRole("button", { name }));
  await waitFor(() => expect(rows("Cancelada")).toHaveLength(1));
  press("migrador", "Cancelar migrador");
  press("retida", "Cancelar retida");
  await waitFor(() => expect(cancelled.mock.calls.map(([id]) => id)).toEqual([running.id, "retida"]));
  press("isolada", "Mesclar isolada");
  await waitFor(() => expect(merged).toHaveBeenCalledWith(isolated.id));
  press("cancelada", "Reenviar cancelada");
  press("testador", "Reenviar testador");
  await waitFor(() => expect(retried.mock.calls.map(([id]) => id)).toEqual(["cancelada", failed.id]));

  approve = false;
  expect((await agent.act({ steps: [{ ref: "Cancelar migrador", action: "press" }] })).ok).toBe(false);
  press("revisor", "Abrir revisor");
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${completed.id}`));
  // A visão e o item são do Quadro e não vão para a tela da execução.
  expect(router.state.location.search).not.toHaveProperty("view");
});

test("carregar mais pede a próxima página só daquele grupo", async () => {
  const many = Array.from({ length: 35 }, (_, i) => makeTask(`feita-${String(i).padStart(2, "0")}`, "completed"));
  tasks = [running, ...many];
  vi.mocked(api.tasks).mockImplementation(async (limit = 50, before, filter = {}) => {
    const all = tasks.filter((task) => matches(task, filter));
    const start = before ? all.findIndex((task) => task.id === before) + 1 : 0;
    return all.slice(start, start + limit);
  });
  await openBoard();
  await waitFor(() => expect(rows("Concluída")).toHaveLength(30));
  expect(screen.queryByRole("button", { name: "Carregar mais em Rodando" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Carregar mais em Concluída" }));
  await waitFor(() => expect(rows("Concluída")).toHaveLength(35));
  expect(vi.mocked(api.tasks)).toHaveBeenCalledWith(30, "feita-29", expect.objectContaining({ status: "completed" }));
  expect(screen.queryByRole("button", { name: "Carregar mais em Concluída" })).toBeNull();
});

const plannedItem: PlannedWorkItem = {
  id: "w1", project_id: "p1", parent_id: null, kind: "task", status: "in_progress", title: "Corrigir o IDOR",
  description: "", criteria: [], dependencies: [], evidence: [], note: null, execution_id: running.id,
  review_required: false, integration_required: false, revision: 1, accepted_at: null,
};

test("a linha abre o item planejado no detalhe, com o número externo, e diz quando é avulsa", async () => {
  vi.mocked(api.plannedWorkOverview).mockResolvedValue({
    items: [plannedItem],
    executions: [{ execution_id: running.id, item_id: "w1" }],
    links: [{ item_id: "w1", provider: "azure_devops", item: "187791", url: "https://dev.azure.com/x/187791" }],
  });
  const router = await openBoard();
  expect(await within(rowOf("revisor")).findByText("avulsa")).toBeTruthy();
  const open = within(rowOf("migrador")).getByRole("button", { name: "Abrir o item #187791 Corrigir o IDOR" });
  expect(within(rowOf("migrador")).queryByText("avulsa")).toBeNull();
  fireEvent.click(open);
  await waitFor(() => expect(router.state.location.search).toMatchObject({ item: "w1" }));
  expect(await screen.findByRole("heading", { name: plannedItem.title })).toBeTruthy();
});

test("sem o planejamento nas telas de execução, a coluna do item some", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", workOnCards: false }));
  await openBoard();
  expect(screen.queryByRole("columnheader", { name: "Item" })).toBeNull();
  expect(within(rowOf("revisor")).queryByText("avulsa")).toBeNull();
});

test("o clique direito na execução oferece as ações da mesma linha", async () => {
  await openBoard();
  const retry = vi.spyOn(api, "retry").mockResolvedValue(makeTask("nova", "queued", { retry_of: failed.id }));
  fireEvent.contextMenu(rowOf("testador"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Reenviar como nova" }));
  await waitFor(() => expect(retry).toHaveBeenCalledWith(failed.id));
});

test("um estado que não carrega avisa e tenta de novo, em vez de parecer vazio", async () => {
  let down = true;
  const answer = vi.mocked(api.tasks).getMockImplementation()!;
  vi.mocked(api.tasks).mockImplementation(async (...args) => {
    if (down && args[2]?.status) throw new Error("fora do ar");
    return answer(...args);
  });
  renderApp("/board?view=executions");
  const alert = (await screen.findByText("Não deu para carregar as tarefas do daemon.")).closest<HTMLElement>("[role=alert]")!;
  down = false;
  fireEvent.click(within(alert).getByRole("button", { name: "Tentar de novo" }));
  await waitFor(() => expect(screen.queryByText("Não deu para carregar as tarefas do daemon.")).toBeNull());
  expect(await screen.findByRole("link", { name: "migrador" })).toBeTruthy();
});
