import { useActionHandler } from "@/lib/actions";
import { renderHook } from "@testing-library/react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ActiveSession, type Project, type Service, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { activeSessionDefaults, taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/p", role: null, model: null,
  autonomy: "full", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: new Date().toISOString(), finished_at: null,
  exit_code: null, session_id: null, cost_usd: 0.12, summary: null, retry_of: null, turns: 1,
};
const sub: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "revisar a migração", parent_id: base.id, root_id: base.id };
const done: Task = { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "já terminou", status: "completed" };
const ev = (task: string, seq: number, e: object) => ({ task_id: task, seq, ts: "2026-11-24T00:00:00Z", ...e }) as TaskEvent;

/** A lista mostra o mesmo que o canvas, que só desenha com largura (o jsdom não mede). */
function open(layout: "list" | "canvas" | "world" = "list", settings: object = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  localStorage.setItem("av.live.layout", JSON.stringify(layout));
}

function setup(tasks: Task[], sessions: ActiveSession[] = [], projects: Project[] = []) {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  if (!vi.isMockFunction(api.activity)) vi.spyOn(api, "activity").mockResolvedValue([]);
  if (!vi.isMockFunction(api.recentEvents)) vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "events").mockImplementation((id) => api.recentEvents(id, 100));
  vi.spyOn(api, "taskTree").mockResolvedValue([]);
  vi.spyOn(api, "taskSubagents").mockResolvedValue([]);
  vi.spyOn(api, "commsTree").mockImplementation(async (root) => ({ root, nodes: [], messages: [], truncated: false }));
  if (!vi.isMockFunction(api.resourceUsage)) {
    vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
  }
  const active = vi.spyOn(api, "activeSessions").mockResolvedValue(sessions);
  const sockets: TestSocket[] = [];
  class TestSocket {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    send = vi.fn();
    close = vi.fn();
    constructor(readonly url: string, readonly protocols: string[]) {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    emit(frame: unknown) { this.onmessage?.({ data: JSON.stringify(frame) }); }
  }
  vi.stubGlobal("WebSocket", TestSocket);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/live"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, active, sockets };
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const service = (patch: Partial<Service>): Service => ({
  id: "s1", project_id: "p1", name: "API", command: "mvn spring-boot:run", cwd: "", env: {},
  created_at: "2026-11-27T10:00:00Z", updated_at: "2026-11-27T10:00:00Z",
  status: "running", exit_code: null, pid: 4242, port: 8080, started_at: new Date(Date.now() - 5 * 60_000).toISOString(),
  started_by: null,
  ...patch,
});

test("cada equipe fica junta, com o que cada um faz, quem parou de dar sinal e a conversa ao lado", async () => {
  open();
  vi.spyOn(api, "activity").mockResolvedValue([{ id: base.id, last_event_at: new Date(Date.now() - 25 * 60_000).toISOString() }]);
  vi.spyOn(api, "recentEvents").mockImplementation(async (id) => id === base.id
    ? [ev(id, 1, { type: "message", text: "Vou **migrar** agora." }), ev(id, 2, { type: "tool_call", id: "a", name: "Bash", input: { command: "sqlx migrate run" } })] : []);
  const { router } = setup([base, sub, done]);

  const team = within(await screen.findByRole("listitem", { name: "migrar o banco" }));
  const lead = team.getByRole("listitem", { name: "Codex" });
  expect(await within(lead).findByText("Bash · sqlx migrate run")).toBeTruthy();
  // Há mais tempo sem evento que o limite: a linha muda de cor.
  await waitFor(() => expect(within(lead).getByText("Bash · sqlx migrate run").parentElement!.className).toContain("text-waiting"));
  expect(team.getByRole("listitem", { name: "revisar a migração" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Terminou agora" })).toBeNull();

  fireEvent.click(within(lead).getByRole("button"));
  // A conversa inteira abre ao lado, com o campo para falar com ele.
  const chat = within(await screen.findByRole("complementary", { name: "Conversa: migrar o banco" }));
  expect((await chat.findByText("migrar")).closest(".av-markdown")).toBeTruthy();
  expect(await chat.findByRole("textbox")).toBeTruthy();
  fireEvent.click(chat.getByRole("button", { name: "Fechar" }));
  expect(screen.queryByRole("complementary", { name: "Conversa: migrar o banco" })).toBeNull();

  fireEvent.click(team.getByRole("link", { name: "migrar o banco" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${base.id}`));
});

test("o que uma conversa delegou aparece embaixo dela", async () => {
  open();
  const chat: Task = { ...base, chat: true, agent: "agy", prompt: "o que este projeto faz?" };
  const helper: Task = { ...sub, chat: true, role: "Revisor" };
  setup([]);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (!filter?.chat ? [] : filter.roots ? [chat] : [helper]));
  const team = within(await screen.findByRole("listitem", { name: "o que este projeto faz?" }));
  expect(await team.findByRole("listitem", { name: "Revisor" })).toBeTruthy();
  expect(team.getByRole("link", { name: "o que este projeto faz?" }).getAttribute("href")).toContain(`/chat/${chat.id}`);
});

test("quem espera o usuário vem primeiro, e a resposta sai dali", async () => {
  open();
  const asking: Task = { ...base, questions: [{ number: 1, text: "Qual porta?", options: ["8080", "9090"], state: "open", created_at: base.created_at }] };
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue({ ...asking, questions: [] });
  setup([asking]);
  const section = within(await screen.findByRole("region", { name: "Precisa de você" }));
  expect(section.getByText("migrar o banco")).toBeTruthy();
  // Uma pergunta só já abre pronta para responder.
  fireEvent.click(section.getByRole("button", { name: /8080/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 1, { option: "A" }));
});

test("muitos terminados viram uma linha, que abre", async () => {
  open();
  const ended = [1, 2, 3, 4].map((n): Task => ({ ...sub, id: `${n}bbbbbbb-2222-3333-4444-555555555555`, prompt: `parte ${n}`, status: n === 4 ? "failed" : "completed", finished_at: new Date().toISOString() }));
  setup([base, ...ended]);
  const team = within(await screen.findByRole("listitem", { name: "migrar o banco" }));
  expect(team.queryByRole("listitem", { name: "parte 1" })).toBeNull();
  fireEvent.click(team.getByRole("button", { name: /3 concluídos.*1 falhou/ }));
  expect(team.getByRole("listitem", { name: "parte 1" })).toBeTruthy();
});

test("sem nada rodando, convida a delegar e mostra o que acabou na última hora", async () => {
  open();
  const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  setup([
    { ...done, finished_at: ago(10), summary: "Tudo certo." }, { ...done, id: "d1", prompt: "deu errado", status: "failed", finished_at: ago(5) },
    { ...done, id: "d2", prompt: "de ontem", finished_at: ago(24 * 60) },
  ]);
  const delegate = vi.fn();
  const heading = await screen.findByRole("heading", { name: "Nada rodando agora" });
  const recent = within(screen.getByRole("region", { name: "Terminou agora" }));
  expect(recent.getAllByRole("link").map((l) => l.textContent)).toEqual(["deu errado", "já terminou"]);
  expect(recent.getByText("Tudo certo.")).toBeTruthy();
  const hook = renderHook(() => useActionHandler("tasks.delegate", delegate));
  fireEvent.click(within(heading.parentElement!).getByRole("button", { name: "Delegar tarefa" }));
  hook.unmount();
  expect(delegate).toHaveBeenCalledOnce();
});

test("sessões do terminal entram com o que fazem, os subagentes e o link", async () => {
  open("list", { liveSessionMinutes: "15" });
  const { router, active } = setup([base], [{ ...activeSessionDefaults,
    agent: "claude_code", id: "s1", cwd: "/projetos/meu app", title: "Corrigir o login", model: "opus", last_event_at: new Date().toISOString(),
    recent: [{ kind: "user", text: "conserta o login", at: null }, { kind: "tool", text: "Bash npm test", at: null }],
    children: [
      { id: "c1", title: "Cores do log", model: null, started_at: null, last_event_at: new Date().toISOString(), recent: [{ kind: "agent", text: "tudo passou", at: null }] },
      { id: "c2", title: null, model: null, started_at: null, last_event_at: new Date(Date.now() - 4 * 60_000).toISOString(), recent: [] },
    ],
  }, { ...activeSessionDefaults,
    // Sessão da própria tarefa: a tarefa já está na tela.
    agent: "codex", id: "s2", cwd: "/p", title: "sessão da tarefa", task_id: base.id, last_event_at: new Date().toISOString(),
  }]);
  const row = within(await screen.findByRole("listitem", { name: "Corrigir o login" }));
  expect(screen.queryByText("sessão da tarefa")).toBeNull();
  expect(active).toHaveBeenCalledWith(15);
  for (const text of ["Sessão local", "Bash npm test", "meu app", "opus"]) expect(row.getByText(text)).toBeTruthy();
  const first = within(row.getByRole("listitem", { name: "Cores do log" }));
  expect(first.getByRole("img", { name: "Trabalhando" })).toBeTruthy();
  expect(first.getByText("tudo passou")).toBeTruthy();
  expect(first.getByRole("link", { name: "Cores do log" }).getAttribute("href")).toContain("/sessions/claude_code/c1");
  expect(within(row.getByRole("listitem", { name: "Sessão sem título" })).getByRole("img", { name: "Parado" })).toBeTruthy();

  fireEvent.click(row.getByRole("button", { name: /Corrigir o login/ }));
  const log = within(await screen.findByRole("complementary", { name: "Conversa: Corrigir o login" }));
  expect(log.getByText("conserta o login")).toBeTruthy();
  fireEvent.click(log.getByRole("link", { name: "Abrir Corrigir o login" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s1"));
});

test("os hooks atualizam o estado de uma sessão, e a encerrada sai", async () => {
  open();
  const session: ActiveSession = { ...activeSessionDefaults, agent: "codex", id: "sessao-hook", cwd: "/p", title: "Sessão do terminal", last_event_at: new Date().toISOString(), phase: "running" };
  const { active, sockets } = setup([], [session]);
  const row = within(await screen.findByRole("listitem", { name: "Sessão do terminal" }));
  const socket = sockets.find((ws) => /\/ws(?:\?|$)/.test(ws.url))!;
  const change = (patch: Partial<ActiveSession>) => {
    active.mockResolvedValue([{ ...session, ...patch }]);
    act(() => socket.emit({ kind: "sessions_changed", data: [{ agent: session.agent, id: session.id }] }));
  };
  change({ phase: "background", background_subagents: 2 });
  expect(await row.findByText("Em segundo plano · 2")).toBeTruthy();
  change({ phase: "waiting" });
  expect(await row.findByText("Aguardando prompt")).toBeTruthy();
  change({ phase: "ended" });
  await waitFor(() => expect(screen.queryByRole("listitem", { name: "Sessão do terminal" })).toBeNull());
});

test("se as sessões do terminal não puderem ser lidas, a tela avisa e o resto continua", async () => {
  open();
  const { active } = setup([base]);
  active.mockRejectedValue(new Error("sem acesso"));
  expect((await screen.findByText("Não deu para ler as sessões ativas.")).getAttribute("role")).toBe("alert");
  expect(await screen.findByRole("listitem", { name: "migrar o banco" })).toBeTruthy();
});

test("o selo do Claude Desktop e o esforço aparecem na sessão", async () => {
  open();
  setup([], [{ ...activeSessionDefaults, id: "desktop", agent: "claude_code", cwd: "/p", phase: "waiting", title: "Preparar ambiente",
    last_event_at: new Date().toISOString(), model: "opus", desktop: { model: "opus", effort: "medium", archived: false } }]);
  const row = within(await screen.findByRole("listitem", { name: "Preparar ambiente" }));
  for (const text of ["Claude Desktop", "medium", "Aguardando prompt"]) expect(row.getByText(text)).toBeTruthy();
});

test("um serviço com processo mostra porta, consumo e os controles", async () => {
  open();
  vi.spyOn(api, "services").mockResolvedValue([service({}), service({ id: "s2", name: "Parado", status: "stopped", pid: null, port: null, started_at: null })]);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({
    daemon: { rss_bytes: 130_000_000, cpu_percent: 0.4 }, services: { s1: { rss_bytes: 912_000_000, cpu_percent: 37.2, processes: 3 } }, sampled_at: "2026-11-27T12:00:00Z",
  });
  const stop = vi.spyOn(api, "stopService").mockResolvedValue(service({ status: "stopped", pid: null, port: null }));
  setup([]);
  const row = within(await screen.findByRole("listitem", { name: "API" }));
  expect(screen.queryByRole("listitem", { name: "Parado" })).toBeNull();
  expect(row.getByRole("button", { name: "Abrir http://localhost:8080 no navegador" })).toBeTruthy();
  expect(await row.findByText(/^912\sMB · CPU 37%$/)).toBeTruthy();
  fireEvent.click(row.getByRole("button", { name: "Abrir o log de API em Serviços" }));
  expect(JSON.parse(localStorage.getItem("av.services.selected")!)).toBe("s1");
  fireEvent.click(row.getByRole("button", { name: "Parar API" }));
  await waitFor(() => expect(stop).toHaveBeenCalledWith("s1"));
});

test("com o consumo dos serviços desligado, a tela não pede /usage", async () => {
  open("list", { serviceUsage: false });
  vi.spyOn(api, "services").mockResolvedValue([service({})]);
  const usage = vi.spyOn(api, "resourceUsage");
  setup([]);
  expect(within(await screen.findByRole("listitem", { name: "API" })).queryByText(/CPU/)).toBeNull();
  expect(usage).not.toHaveBeenCalled();
});

test("o canvas é o padrão: o usuário no topo, a equipe embaixo, e o clique num cartão abre a conversa", async () => {
  open("canvas");
  localStorage.removeItem("av.live.layout");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  setup([base, { ...sub, role: "Revisor" }], [{ ...activeSessionDefaults, agent: "codex", id: "s1", cwd: "/p", title: "No terminal", last_event_at: new Date().toISOString() }]);
  expect((await screen.findByRole("radio", { name: "Canvas" })).getAttribute("aria-checked")).toBe("true");
  const card = (name: RegExp) => screen.findByRole("button", { name, hidden: true });
  expect(await card(/^você/)).toBeTruthy();
  expect(await card(/No terminal.*Sessão local/)).toBeTruthy();
  fireEvent.click(await card(/^Revisor/));
  expect(await screen.findByRole("complementary", { name: /^Conversa: / })).toBeTruthy();
});

test("no canvas, a cor do cartão é o estado, e o que espera o usuário ou parou de dar sinal a vence", async () => {
  open("canvas");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  const other = (n: number, role: string, extra: Partial<Task>): Task => ({ ...sub, id: `${n}bbbbbbb-2222-3333-4444-555555555555`, role, ...extra });
  const quiet = other(1, "Parado", {});
  vi.spyOn(api, "activity").mockResolvedValue([{ id: quiet.id, last_event_at: new Date(Date.now() - 3_600_000).toISOString() }]);
  setup([base, quiet, other(2, "Pede", { waiting: "permission" }), other(3, "Trabalha", {}), other(4, "Falhou", { status: "failed", finished_at: new Date().toISOString() })]);
  // Quem espera o usuário também tem um botão no painel de cima: aqui só valem os do canvas.
  const box = async (name: RegExp) => (await screen.findAllByRole("button", { name, hidden: true }))
    .flatMap((button) => button.closest<HTMLElement>("[style*='--chat']") ?? [])[0]!;
  await waitFor(async () => expect((await box(/^Parado/)).className).toContain("border-s-waiting"));
  expect((await box(/^Pede/)).className).toContain("border-s-waiting");
  for (const [name, color] of [[/^Trabalha/, "running"], [/^Falhou/, "failed"]] as const) {
    const card = await box(name);
    expect(card.style.getPropertyValue("--chat")).toBe(`var(--color-${color})`);
    expect(card.className).not.toContain("border-s-waiting");
    // A cor não é o único sinal.
    expect(card.querySelector(`[data-status=${color}]`)).toBeTruthy();
  }
});

test("sem nada rodando, o canvas fica livre, sem aviso por cima", async () => {
  open("canvas");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  const { active } = setup([]);
  expect(await screen.findByRole("button", { name: /^você/, hidden: true })).toBeTruthy();
  await waitFor(() => expect(active).toHaveBeenCalled());
  await act(async () => {});
  expect(screen.queryByRole("heading", { name: "Nada rodando agora" })).toBeNull();
  // Na lista, o convite continua.
  fireEvent.click(screen.getByRole("radio", { name: "Lista" }));
  expect(await screen.findByRole("heading", { name: "Nada rodando agora" })).toBeTruthy();
});

test("o Mundo mostra cada equipe no próprio terreno, abre a conversa e troca de visual sem perder nada", async () => {
  open("world");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  vi.spyOn(api, "recentEvents").mockImplementation(async (id) => id === base.id ? [ev(id, 1, { type: "tool_call", id: "a", name: "Bash", input: { command: "sqlx migrate run" } })] : []);
  setup([{ ...base, questions: [{ number: 1, text: "Qual porta?", options: ["8080"], state: "open", created_at: base.created_at }] }, sub]);
  const actor = (name: RegExp) => screen.findByRole("button", { name, hidden: true });
  const world = () => document.querySelector("[data-skin]")!;
  await actor(/^migrar o banco · Codex · esperando você$/);
  await actor(/^revisar a migração · Codex · trabalhando$/);
  // Quem espera o usuário ganha a luz do farol e a pergunta na placa.
  const plot = world().querySelector("[data-state=waiting]")!;
  expect(plot.textContent).toContain("Qual porta?");
  expect(world().querySelectorAll("[data-beam]")).toHaveLength(1);

  expect(world().getAttribute("data-skin")).toBe("island");
  fireEvent.click(screen.getByRole("radio", { name: "Pixel art", hidden: true }));
  await waitFor(() => expect(world().getAttribute("data-skin")).toBe("pixel"));
  fireEvent.click(await actor(/^migrar o banco · /));
  expect(await screen.findByRole("complementary", { name: "Conversa: migrar o banco" })).toBeTruthy();
});

test("sem nada rodando, o Mundo fica só com a casa do usuário, e o farol apagado", async () => {
  open("world");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  setup([]);
  expect(await screen.findByText("você")).toBeTruthy();
  expect(document.querySelectorAll("[data-state], [data-beam]")).toHaveLength(0);
});

test("no Mundo, apontar um mascote mostra quem delegou, o que travou cochila e o botão direito traz as ações", async () => {
  open("world");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  vi.spyOn(api, "activity").mockResolvedValue([{ id: sub.id, last_event_at: new Date(Date.now() - 25 * 60_000).toISOString() }]);
  const grandchild: Task = { ...sub, id: "eeeeeeee-2222-3333-4444-555555555555", prompt: "ler o esquema", parent_id: sub.id };
  setup([base, sub, grandchild]);
  const actor = (name: RegExp) => screen.findByRole("button", { name, hidden: true });
  const orders = () => [...document.querySelectorAll("[data-order]")].map((link) => link.getAttribute("data-order"));

  const stuck = await actor(/^revisar a migração · Codex · sem dar sinal$/);
  expect(document.querySelector("[data-state=stalled]")).toBeTruthy();
  await actor(/^ler o esquema · .* · pedido de revisar a migração$/);
  expect(orders()).toEqual([]);
  // Quem pediu a ele e o que ele pediu.
  fireEvent.focus(stuck);
  expect(orders()).toEqual([`task:${sub.id}`, `task:${grandchild.id}`]);
  fireEvent.blur(stuck);
  expect(orders()).toEqual([]);

  fireEvent.contextMenu(stuck);
  expect((await screen.findAllByRole("menuitem")).length).toBeGreaterThan(1);
});

test("no Mundo, quem acabou de terminar comemora, e quem terminou antes já descansa", async () => {
  open("world");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  const ended = (id: string, prompt: string, ago: number): Task => ({ ...sub, id, prompt, status: "completed", finished_at: new Date(Date.now() - ago).toISOString() });
  setup([{ ...base, started_at: new Date(Date.now() - 5 * 60_000).toISOString() }, ended("eeeeeeee-2222-3333-4444-555555555555", "agora", 500), ended("ffffffff-2222-3333-4444-555555555555", "antes", 60_000)]);
  expect(await screen.findByRole("button", { name: /^agora · .* · terminou$/, hidden: true })).toBeTruthy();
  expect(screen.getByRole("button", { name: /^antes · .* · parado$/, hidden: true })).toBeTruthy();
});

test("no Mundo, a pergunta se responde na placa, sem abrir a conversa", async () => {
  open("world");
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue({ ...base, questions: [] });
  setup([{ ...base, questions: [{ number: 1, text: "Qual banco?", options: ["Postgres", "SQLite"], state: "open", created_at: base.created_at }] }]);
  fireEvent.click(await screen.findByRole("button", { name: "Responder: migrar o banco", hidden: true }));
  const box = await screen.findByRole("dialog");
  fireEvent.click(within(box).getByRole("button", { name: /Postgres/ }));
  await waitFor(() => expect(answer).toHaveBeenCalled());
  expect(screen.queryByRole("complementary", { name: /migrar o banco/ })).toBeNull();
});

test("antes de as tarefas chegarem, e se não chegarem, a lista não diz que nada está rodando", async () => {
  open();
  let refuse!: (error: Error) => void;
  const waiting = new Promise<Task[]>((_, reject) => { refuse = reject; });
  waiting.catch(() => {});
  setup([]);
  vi.mocked(api.tasks).mockReturnValue(waiting);
  expect(await screen.findByText("Procurando quem está trabalhando…")).toBeTruthy();
  expect(screen.queryByText("Nada rodando agora")).toBeNull();
  await act(async () => refuse(new Error("sem conexão")));
  await waitFor(() => expect(screen.queryByText("Procurando quem está trabalhando…")).toBeNull());
  expect(screen.getByRole("heading", { name: "Mural ao vivo" }).closest("section")!.textContent).toContain("sem conexão");
  expect(screen.queryByText("Nada rodando agora")).toBeNull();
});

test("se todos os terminados falharam, a linha não fala em zero concluídos", async () => {
  open();
  const ended = [1, 2, 3, 4].map((n): Task => ({ ...sub, id: `${n}bbbbbbb-2222-3333-4444-555555555555`, prompt: `parte ${n}`, status: "failed", finished_at: new Date().toISOString() }));
  setup([base, ...ended]);
  const team = within(await screen.findByRole("listitem", { name: "migrar o banco" }));
  expect((await team.findByRole("button", { name: /4 falharam/ })).textContent).toBe("4 falharam");
});

test("na lista, a conversa entre equipes é uma linha em cada uma, e abre quem recebeu", async () => {
  open();
  const chat: Task = { ...base, id: "dddddddd-2222-3333-4444-555555555555", prompt: "coordenar" };
  setup([base, chat]);
  const node = (task: Task) => ({ kind: "task" as const, id: task.id });
  vi.spyOn(api, "commsTree").mockImplementation(async (root) => ({ root, nodes: [], truncated: false, messages: [{
    id: "authored:1", from: node(chat), from_name: "Assistente", to: node(base), to_name: null, body: "mescle", content: "text", status: "read", confidence: "exact",
    handback: false, tag: "instruction", author: { kind: "assistant", task: chat.id, name: "Assistente", approved: true }, sent_at: "2026-11-24T00:00:00Z", delivered_at: null, read_at: null,
  }] }));
  for (const name of ["migrar o banco", "coordenar"]) {
    expect(await within(await screen.findByRole("listitem", { name })).findByRole("button", { name: /coordenar → migrar o banco/ })).toBeTruthy();
  }
  fireEvent.click(screen.getAllByRole("button", { name: /coordenar → migrar o banco/ })[0]!);
  expect(await screen.findByRole("complementary", { name: /migrar o banco/ })).toBeTruthy();
});
