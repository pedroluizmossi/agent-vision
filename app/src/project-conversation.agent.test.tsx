import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Bot, type Preset, type Project, type Task, type TaskEvent, type TaskWorktree } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";
import { scrolledUp } from "@/test/scroll";

const project: Project = { id: "p1", name: "loja", path: "/home/dev/loja", created_at: "2026-12-01T00:00:00Z" };

const lead: Preset = {
  id: "lead", name: "Tech lead", description: "", agent: "claude_code", model: "opus", effort: "high", autonomy: "full",
  isolated: true, instructions: "", delegates_to: [], created_at: "", updated_at: "",
  builtin: "tech_lead",
};

const meta = { "av.conversation": "project" };

const base: Task = { ...taskDefaults,
  id: "c0000000-0000-0000-0000-000000000001",
  agent: "claude_code",
  prompt: "Organize o checkout",
  cwd: project.path,
  autonomy: "full",
  status: "waiting",
  created_at: "2026-12-02T10:00:00Z",
  started_at: "2026-12-02T10:00:00Z",
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
  preset_id: "lead",
  role: "Tech lead",
  meta,
};

const worktree: TaskWorktree = { repo: project.path, name: "w", path: "/w", dir: "/w", branch: "av/w", base: "abc", commit: null, state: "active" };

let minute = 0;
const sub = (id: string, prompt: string, extra: Partial<Task>): Task => ({
  ...base, id, prompt, meta: undefined, preset_id: null, role: null, parent_id: base.id, root_id: base.id,
  created_at: `2026-12-02T10:${String(++minute).padStart(2, "0")}:00Z`, ...extra,
});

const subtasks = [
  sub("s-pergunta", "Ajustar o frete", { status: "completed", asking: true }),
  sub("s-aprovacao", "Migrar o banco", { status: "running", waiting: "permission" }),
  sub("s-revisao", "Refazer o carrinho", { status: "review", worktree }),
  sub("s-rodando", "Testar o pagamento", { status: "running" }),
  sub("s-ociosa", "Mapear os cupons", { status: "completed" }),
  sub("s-encerrada", "Trocar a fonte", { status: "cancelled" }),
];

const events = (task: Task): TaskEvent[] =>
  [
    { type: "user_message", text: task.prompt },
    { type: "message", text: `Combinado: ${task.prompt.toLowerCase()}.` },
  ].map((e, i) => ({ ...e, task_id: task.id, seq: i + 1, ts: task.created_at }) as TaskEvent);

let conversations: Task[] = [];
let all: Task[] = [];

const agent = createAgent({ allow: () => true });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  minute = 0;
  conversations = [];
  all = [];
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) =>
    filter?.meta?.["av.conversation"] === "project" && filter.project === project.id ? conversations : []);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    const found = all.find((t) => t.id === id);
    if (!found) throw new ApiError("tarefa não encontrada", 404);
    return found;
  });
  vi.spyOn(api, "taskTree").mockImplementation(async (id) => all.filter((t) => t.id === id || t.root_id === id));
  vi.spyOn(api, "events").mockImplementation(async (id) => events(all.find((t) => t.id === id) ?? base));
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "presets").mockResolvedValue([lead]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderAt(path: string) {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

test("sem conversa, a primeira mensagem com @bot abre o coordenador e pede ao bot como subtarefa dele", async () => {
  const created: Task = { ...base, id: "c0000000-0000-0000-0000-000000000008", status: "queued" };
  vi.spyOn(api, "bots").mockResolvedValue([{ id: "b1", name: "Revisor", description: "", avatar: null } as unknown as Bot]);
  const submit = vi.spyOn(api, "submit").mockImplementation(async () => {
    conversations = [created];
    all = [created];
    return created;
  });
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue({ ...created, id: "b0000000-0000-0000-0000-000000000001", parent_id: created.id });
  renderAt(`/projects/${project.id}/conversation`);
  await screen.findByText(/Tech lead divide o trabalho em subtarefas/);

  const result = await agent.act({
    steps: [{ ref: "Mensagem para o coordenador", action: "setValue", args: ["@Revisor revise o checkout"] }],
  });
  expect(result.ok, result.error?.message).toBe(true);
  expect(await screen.findByText("A conversa abre com um pedido ao Revisor, não ao agent. O resultado volta para ela.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Começar a conversa" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    preset_id: "lead",
    meta,
    prompt: expect.stringMatching(/^Pedi ao bot Revisor: revise o checkout\n\n/),
  })));
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", {
    prompt: "revise o checkout", source: "manual", parent_id: created.id, context: false, client_ref: `ask-${created.id}`,
  }));
});

test("sem conversa, a primeira mensagem abre o coordenador na raiz do projeto, marcado como conversa", async () => {
  const created: Task = { ...base, id: "c0000000-0000-0000-0000-000000000009", prompt: "Revise o fluxo de pedidos", status: "queued" };
  const submit = vi.spyOn(api, "submit").mockImplementation(async () => {
    conversations = [created];
    all = [created];
    return created;
  });
  renderAt(`/projects/${project.id}/conversation`);

  await screen.findByText(/Tech lead divide o trabalho em subtarefas/);
  expect(screen.getByText("As subtarefas que o coordenador delegar aparecem aqui, agrupadas pelo que esperam.")).toBeTruthy();

  const result = await agent.act({
    steps: [
      { ref: "Mensagem para o coordenador", action: "setValue", args: ["Revise o fluxo de pedidos"] },
      { ref: "Começar a conversa", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(1));
  expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    agent: "claude_code",
    prompt: "Revise o fluxo de pedidos",
    cwd: project.path,
    // Modelo, esforço e conta do preset e dos padrões entram no daemon.
    preset_id: "lead",
    // Autonomia total do preset só por escolha de quem envia; a coordenadora fica na pasta do projeto.
    autonomy: "full",
    isolated: false,
    meta,
  }));

  // A conversa criada toma o lugar do começo, com a caixa de mensagem dela.
  await screen.findByRole("button", { name: "Nova conversa" });
  expect(screen.queryByRole("textbox", { name: "Mensagem para o coordenador" })).toBeNull();
});

test("mostra a conversa aberta mais recente e as subtarefas agrupadas pelo que esperam", async () => {
  const older: Task = { ...base, id: "c0000000-0000-0000-0000-000000000002", prompt: "Conversa antiga", created_at: "2026-12-01T09:00:00Z", status: "completed" };
  const closed: Task = { ...base, id: "c0000000-0000-0000-0000-000000000003", prompt: "Conversa encerrada", created_at: "2026-12-03T09:00:00Z", status: "completed", closed_at: "2026-12-03T10:00:00Z" };
  conversations = [closed, base, older];
  all = [base, older, closed, ...subtasks];
  renderAt(`/projects/${project.id}/conversation`);

  await screen.findByText("Combinado: organize o checkout.");
  expect(screen.getByRole("combobox", { name: "Conversa" })).toBeTruthy();

  const panel = within(await screen.findByRole("complementary", { name: "Subtarefas" }));
  const group = (name: RegExp) => panel.findByRole("region", { name });
  const links = (region: HTMLElement) => within(region).getAllByRole("link").map((link) => link.textContent);

  expect(links(await group(/^Sua vez/))).toEqual([
    "Ajustar o fretePergunta aberta",
    "Migrar o bancoPergunta do agent",
  ]);
  expect(links(await group(/^Em revisão/))).toEqual(["Refazer o carrinhoPara revisar"]);
  expect(links(await group(/^Rodando/))).toEqual(["Testar o pagamentoRodando"]);
  expect(links(await group(/^Ociosa/))).toEqual(["Mapear os cuponsConcluída"]);
  expect(links(await group(/^Encerrada/))).toEqual(["Trocar a fonteCancelada"]);
  // A conversa encerrada fica fora da escolha; a coordenadora não aparece entre as subtarefas.
  expect(panel.queryByRole("link", { name: /Organize o checkout/ })).toBeNull();
});

test("enviar uma mensagem leva ao fim quem tinha rolado a conversa para cima", async () => {
  const idle: Task = { ...base, status: "completed" };
  conversations = [idle];
  all = [idle];
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(idle);
  renderAt(`/projects/${project.id}/conversation`);
  const area = scrolledUp(await screen.findByText("Combinado: organize o checkout."));
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "e o frete?" } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenCalled());
  await waitFor(() => expect(area.scrollTop).toBeGreaterThanOrEqual(799));
});

test("uma subtarefa abre na tela dela, com a própria conversa", async () => {
  conversations = [base];
  all = [base, ...subtasks];
  const router = renderAt(`/projects/${project.id}/conversation`);

  const panel = within(await screen.findByRole("complementary", { name: "Subtarefas" }));
  fireEvent.click(await panel.findByRole("link", { name: /Ajustar o frete/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/s-pergunta"));
  await screen.findByText("Combinado: ajustar o frete.");
  expect(screen.queryByRole("complementary", { name: "Subtarefas" })).toBeNull();
});

test("enviar de novo enquanto o pedido ao bot não volta não abre outra conversa", async () => {
  const created: Task = { ...base, id: "c0000000-0000-0000-0000-000000000008", status: "queued" };
  vi.spyOn(api, "bots").mockResolvedValue([{ id: "b1", name: "Revisor", description: "", avatar: null } as unknown as Bot]);
  // A lista de conversas ainda não trouxe a nova: o começo continua na tela.
  const submit = vi.spyOn(api, "submit").mockResolvedValue(created);
  const runBot = vi.spyOn(api, "runBot").mockImplementation(() => new Promise(() => {}));
  renderAt(`/projects/${project.id}/conversation`);
  await screen.findByText(/Tech lead divide o trabalho em subtarefas/);
  const prompt = screen.getByRole("textbox", { name: "Mensagem para o coordenador" });
  fireEvent.input(prompt, { target: { value: "@Revisor revise o checkout" } });
  await screen.findByText(/A conversa abre com um pedido ao Revisor/);
  const form = prompt.closest("form")!;
  fireEvent.submit(form);
  await waitFor(() => expect(runBot).toHaveBeenCalledTimes(1));
  fireEvent.submit(form);
  await new Promise((done) => setTimeout(done, 50));
  expect(submit).toHaveBeenCalledTimes(1);
});
