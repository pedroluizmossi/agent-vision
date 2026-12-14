import { useActionHandler } from "@/lib/actions";
import { renderHook } from "@testing-library/react";
import { createAgent } from "@ui-sdk/react/agent";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ActiveSession, type Project, type Service, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { activeSessionDefaults, taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/p", role: null, model: null,
  autonomy: "edit", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: new Date().toISOString(), finished_at: null,
  exit_code: null, session_id: null, cost_usd: 0.12, summary: null, retry_of: null, turns: 1,
};
const sub: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "revisar a migração", parent_id: base.id, root_id: base.id };
const done: Task = { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "já terminou", status: "completed" };
const ev = (task: string, seq: number, e: object) => ({ task_id: task, seq, ts: "2026-11-24T00:00:00Z", ...e }) as TaskEvent;

function setup(tasks: Task[], sessions: ActiveSession[] = [], projects: Project[] = []) {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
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

test("o narrador do mural é um ícone com o estado, fala nos cartões e pode ser desligado e religado", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const speak = vi.fn();
  const cancel = vi.fn();
  vi.stubGlobal("speechSynthesis", { speak, cancel });
  vi.stubGlobal("SpeechSynthesisUtterance", class { constructor(readonly text: string) {} });
  vi.spyOn(api, "task").mockResolvedValue(base);
  const { sockets } = setup([base]);
  const button = () => screen.getByRole("button", { name: /^Narrador Spark:/ });
  await screen.findByRole("button", { name: "Narrador Spark: Texto · 15 s" });
  const socket = sockets.find((ws) => ws.url.includes("/live/narration?"))!;
  expect(socket.url).toContain("interval_secs=15&language=pt-BR");
  expect(socket.protocols).toContain("av.v1");
  // Sem fala de fora do mural, não há balão: só o ícone, com o estado no menu.
  expect(screen.queryByRole("complementary", { name: "Narrador Spark" })).toBeNull();
  fireEvent.click(button());
  expect(await screen.findByText("Aguardando atividade em chats, tarefas e sessões locais.")).toBeTruthy();
  fireEvent.click(button());

  // A tarefa está no mural: a fala vai para o topo do cartão dela.
  act(() => socket.emit({ kind: "narration", text: "O agente terminou o teste.", task_id: base.id }));
  const card = within(await screen.findByRole("listitem", { name: /migrar o banco/ }));
  expect(within(await card.findByRole("list", { name: "Narração" })).getByText("O agente terminou o teste.")).toBeTruthy();
  expect(screen.queryByRole("complementary", { name: "Narrador Spark" })).toBeNull();
  // Sem cartão no mural, a fala aparece no balão, com o link para a origem.
  act(() => socket.emit({ kind: "narration", text: "A sessão local concluiu a verificação.", session: { agent: "codex", id: "local-1" } }));
  const narrator = within(await screen.findByRole("complementary", { name: "Narrador Spark" }));
  expect(narrator.getByText("A sessão local concluiu a verificação.")).toBeTruthy();
  expect(narrator.queryByText("O agente terminou o teste.")).toBeNull();
  const latest = within(narrator.getAllByRole("listitem")[0]!);
  expect(latest.getByRole("link", { name: "Abrir origem" }).getAttribute("href")).toContain("/sessions/codex/local-1");
  expect(speak).not.toHaveBeenCalled();

  const choose = async (name: string) => {
    if (button().getAttribute("aria-expanded") !== "true") fireEvent.click(button());
    fireEvent.click(await screen.findByRole("menuitemradio", { name }));
  };
  await choose("5 s");
  expect(socket.close).toHaveBeenCalledOnce();
  await waitFor(() => expect(sockets.at(-1)?.url).toContain("interval_secs=5"));
  const reconnected = sockets.at(-1)!;
  await choose("Texto e voz");
  act(() => reconnected.emit({ kind: "narration", text: "Ainda falta a revisão." }));
  expect(speak).toHaveBeenCalledWith(expect.objectContaining({ text: "Ainda falta a revisão.", lang: "pt-BR" }));
  act(() => reconnected.emit({ kind: "unavailable" }));
  expect(button().getAttribute("aria-label")).toBe("Narrador Spark: Spark temporariamente indisponível no llama-swap.");
  await choose("Desligado");
  expect(reconnected.close).toHaveBeenCalledOnce();
  expect(cancel).toHaveBeenCalledOnce();
  expect(screen.queryByRole("complementary", { name: "Narrador Spark" })).toBeNull();
  await waitFor(() => expect(screen.queryByRole("list", { name: "Narração" })).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.settings")!)).toMatchObject({ liveNarrationMode: "off", liveNarrationInterval: "5" });
  // Desligado, o ícone continua no mural para religar.
  expect(button().getAttribute("aria-label")).toBe("Narrador Spark: Desligado");
  const before = sockets.length;
  await choose("Texto");
  await waitFor(() => expect(sockets.length).toBe(before + 1));
});

test("a fala de uma subtarefa sem cartão próprio aparece no cartão da mãe", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const { sockets } = setup([base, sub]);
  await screen.findByRole("button", { name: "Narrador Spark: Texto · 15 s" });
  const socket = sockets.find((ws) => ws.url.includes("/live/narration?"))!;
  act(() => socket.emit({ kind: "narration", text: "A revisão achou um problema.", task_id: sub.id }));
  const card = within(await screen.findByRole("listitem", { name: /migrar o banco/ }));
  expect(within(await card.findByRole("list", { name: "Narração" })).getByText("A revisão achou um problema.")).toBeTruthy();
  expect(screen.queryByRole("complementary", { name: "Narrador Spark" })).toBeNull();
});

test("o mural mantém as falas recentes em ordem e permite expandir o histórico", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const { router, sockets } = setup([]);
  await screen.findByRole("button", { name: "Narrador Spark: Texto · 15 s" });
  const socket = sockets.find((ws) => ws.url.includes("/live/narration?"))!;

  act(() => {
    for (let i = 1; i <= 14; i++) {
      socket.emit({ kind: "narration", text: `Fala ${i}`, session: { agent: "claude_code", id: `local-${i}` } });
    }
  });
  const narrator = within(await screen.findByRole("complementary", { name: "Narrador Spark" }));
  await narrator.findByText("Fala 14");
  const list = within(narrator.getByRole("list", { name: "Falas recentes" }));
  expect(list.getAllByRole("listitem")).toHaveLength(3);
  expect(list.getAllByRole("listitem")[0]?.textContent).toContain("Fala 14");
  expect(list.getAllByRole("listitem")[0]?.querySelector("time")?.dateTime).toBeTruthy();
  expect(list.getAllByRole("listitem")[2]?.textContent).toContain("Fala 12");
  fireEvent.click(narrator.getByRole("button", { name: "Ver mais 9" }));
  expect(list.getAllByRole("listitem")).toHaveLength(12);
  expect(list.getByText("Fala 3")).toBeTruthy();
  expect(list.queryByText("Fala 2")).toBeNull();
  fireEvent.click(narrator.getByRole("button", { name: "Ver menos" }));
  expect(list.getAllByRole("listitem")).toHaveLength(3);

  await act(() => router.navigate({ to: "/" }));
  await act(() => router.navigate({ to: "/live" }));
  const reopened = within(await screen.findByRole("list", { name: "Falas recentes" }));
  expect(reopened.getByText("Fala 14")).toBeTruthy();
});

test("o mural mostra a atividade das tarefas ativas e esconde subtarefas se pedir", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([base, sub, done]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 2, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([{ id: base.id, last_event_at: new Date(Date.now() - 25 * 60_000).toISOString() }]);
  vi.spyOn(api, "recentEvents").mockImplementation(async (id) =>
    id === base.id
      ? [ev(id, 1, { type: "tool_call", id: "a", name: "Bash", input: { command: "sqlx migrate run" } }), ev(id, 2, { type: "message", text: "Migração aplicada." })]
      : [],
  );
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("link", { name: "Ao vivo" }));
  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  const card = within(await within(wall).findByRole("listitem", { name: "migrar o banco" }));
  expect(await card.findByText("sem atividade há 25 min")).toBeTruthy();
  expect(await card.findByText("sqlx migrate run", { exact: false })).toBeTruthy();
  expect(card.getByText("Migração aplicada.")).toBeTruthy();
  expect(within(wall).queryByRole("listitem", { name: "já terminou" })).toBeNull();

  // A subtarefa fica na faixa da tarefa mãe (aberta por padrão), numa linha com link para ela, e não
  // como cartão.
  const strip = card.getByRole("button", { name: "1 subtarefa" });
  expect(strip.getAttribute("aria-expanded")).toBe("true");
  expect(within(wall).getAllByRole("listitem", { name: "revisar a migração" }).some((li) => li.className.includes("rounded-lg"))).toBe(false);
  const row = within(card.getByRole("listitem", { name: "revisar a migração" }));
  expect(row.getByRole("img", { name: "Trabalhando" })).toBeTruthy();
  expect(row.getByRole("link", { name: "revisar a migração" }).getAttribute("href")).toContain(sub.id);
  expect(row.getByText("Codex")).toBeTruthy();
  // Recolhida, sobra só a contagem.
  fireEvent.click(strip);
  expect(card.queryByRole("listitem", { name: "revisar a migração" })).toBeNull();

  // Ligado, as subtarefas ganham também um cartão próprio.
  fireEvent.click(screen.getByRole("switch", { name: "Subtarefas como cartões" }));
  await waitFor(() =>
    expect(within(wall).getAllByRole("listitem", { name: "revisar a migração" }).some((li) => li.className.includes("rounded-lg"))).toBe(true),
  );
  expect(JSON.parse(localStorage.getItem("av.live.subtaskCards")!)).toBe(true);
});

test("uma subtarefa cuja mãe já terminou aparece como cartão", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  setup([{ ...base, status: "completed", finished_at: "2026-11-24T01:00:00Z" }, sub]);
  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  expect(await within(wall).findByRole("listitem", { name: "revisar a migração" })).toBeTruthy();
  expect(within(wall).queryByRole("listitem", { name: "migrar o banco" })).toBeNull();
  expect(screen.queryByRole("switch", { name: "Subtarefas como cartões" })).toBeNull();
});

test("sem nada rodando, o mural convida a delegar e lista as últimas que terminaram", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const failed: Task = { ...base, id: "dddddddd-2222-3333-4444-555555555555", prompt: "deu errado", status: "failed", finished_at: "2026-11-24T02:00:00Z" };
  const ok: Task = { ...done, finished_at: "2026-11-24T01:00:00Z" };
  const { router } = setup([ok, failed]);
  const delegate = vi.fn();


  const heading = await screen.findByRole("heading", { name: "Nada rodando agora" });
  expect(screen.queryByRole("switch", { name: "Incluir subtarefas" })).toBeNull();
  const recent = screen.getByRole("list", { name: "Terminadas há pouco" });
  const links = within(recent).getAllByRole("link");
  expect(links.map((l) => l.textContent)).toEqual([expect.stringContaining("deu errado"), expect.stringContaining("já terminou")]);
  expect(links[0].textContent).toContain("Falhou");

  const hook = renderHook(() => useActionHandler("tasks.delegate", delegate));
  fireEvent.click(within(heading.parentElement!).getByRole("button", { name: "Delegar tarefa" }));
  hook.unmount();
  expect(delegate).toHaveBeenCalledOnce();
  fireEvent.click(links[1]);
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${done.id}`));
});

test("sessões locais ativas entram no mesmo mural, com linhas recentes e link", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", liveSessionMinutes: "15" }));
  const { router, active } = setup([base], [{ ...activeSessionDefaults,
    agent: "claude_code", id: "s1", cwd: "/projetos/meu app", title: "Corrigir o login", model: "opus",
    last_event_at: new Date().toISOString(), started_at: new Date(Date.now() - 5 * 60_000).toISOString(),
    recent: [{ kind: "user", text: "conserta o login", at: null }, { kind: "tool", text: "Bash npm test", at: null }],
  }, { ...activeSessionDefaults,
    // Sessão da própria tarefa: a tarefa já está no mural.
    agent: "codex", id: "s2", cwd: "/p", title: "sessão da tarefa", task_id: base.id, last_event_at: new Date().toISOString(),
  }]);

  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  const card = within(await within(wall).findByRole("listitem", { name: "Corrigir o login" }));
  expect(within(wall).getByRole("listitem", { name: "migrar o banco" })).toBeTruthy();
  expect(within(wall).queryByRole("listitem", { name: "sessão da tarefa" })).toBeNull();
  expect(card.getByText("Sessão local")).toBeTruthy();
  expect(card.getByRole("img", { name: "Ativa no último minuto" })).toBeTruthy();
  expect(card.getByText("conserta o login")).toBeTruthy();
  // A ferramenta vira uma linha do bloco de ferramentas: nome e resumo, com o texto inteiro no title.
  expect(card.getByTitle("Bash npm test").textContent).toContain("npm test");
  expect(card.getByText("meu app")).toBeTruthy();
  expect(card.getByText("opus")).toBeTruthy();
  expect(card.getByText(/^aberta há 5 min/)).toBeTruthy();
  expect(active).toHaveBeenCalledWith(15);
  expect(screen.getByText(/últimos 15 minutos/)).toBeTruthy();
  expect(screen.queryByRole("switch", { name: "Incluir subtarefas" })).toBeNull();

  fireEvent.click(card.getByRole("link", { name: /Corrigir o login/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s1"));
});

const service = (patch: Partial<Service>): Service => ({
  id: "s1", project_id: "p1", name: "API", command: "mvn spring-boot:run", cwd: "", env: {},
  created_at: "2026-11-27T10:00:00Z", updated_at: "2026-11-27T10:00:00Z",
  status: "running", exit_code: null, pid: 4242, port: 8080, started_at: new Date(Date.now() - 5 * 60_000).toISOString(),
  started_by: null,
  ...patch,
});

/** O WebSocket do log de cada serviço, para o teste entregar bytes como o daemon. */
function logSockets() {
  const sockets: { url: string; onmessage?: (e: { data: unknown }) => void }[] = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (e: { data: unknown }) => void;
    constructor(public url: string) {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    close() {}
  });
  return async (id: string, log: string) => {
    const socket = await waitFor(() => {
      const found = sockets.findLast((s) => s.url.endsWith(`/api/services/${id}/ws`));
      expect(found?.onmessage).toBeTruthy();
      return found!;
    });
    socket.onmessage!({ data: new TextEncoder().encode(log).buffer });
  };
}

test("serviços com processo têm faixa própria, com o log compacto e os controles", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "services").mockResolvedValue([service({}), service({ id: "s2", name: "Parado", status: "stopped", pid: null, port: null, started_at: null })]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([{
    id: "java", label: "Java", stack_frame: null,
    log_lines: [String.raw`^(?<level>[A-Z]+)\s+\[(?<thread>[^\]]*)\]\s+(?<logger>\S+) - (?<message>.*)$`],
  }] as never);
  const stop = vi.spyOn(api, "stopService").mockResolvedValue(service({ status: "stopped", pid: null, port: null }));
  setup([base]);
  const send = logSockets();

  const strip = await screen.findByRole("list", { name: "1 serviço rodando" });
  const card = within(await within(strip).findByRole("listitem", { name: "API" }));
  expect(screen.queryByRole("listitem", { name: "Parado" })).toBeNull();
  // A tarefa fica na grade de baixo, que ganha título quando há serviços.
  expect(screen.getByRole("heading", { name: "1 tarefa ou sessão" })).toBeTruthy();
  expect(within(screen.getByRole("list", { name: "Mural ao vivo" })).getByRole("listitem", { name: "migrar o banco" })).toBeTruthy();
  expect(card.getByRole("img", { name: "Serviço" })).toBeTruthy();
  expect(card.getByText("Rodando")).toBeTruthy();
  expect(card.getByText("PID 4242")).toBeTruthy();
  expect(card.getByText(/^no ar há 5 min/)).toBeTruthy();
  expect(card.getByRole("button", { name: "Abrir http://localhost:8080 no navegador" })).toBeTruthy();
  expect(card.getByText("Ainda sem saída.")).toBeTruthy();

  await send("s1", [
    "INFO  [app.thread-pool-6] com.x.Server - Starting server",
    "\u001b[31mERROR\u001b[0m [main] com.x.Db - Falhou",
    "com.x.DbException: sem conexão",
    "\tat com.x.Db.open(Db.java:10)",
    "\tat com.x.Main.main(Main.java:3)",
    "",
  ].join("\n"));
  // Thread e pacote saem; ficam nível, logger curto e mensagem.
  expect(await card.findByText("Starting server")).toBeTruthy();
  expect(card.getByText("Server")).toBeTruthy();
  expect(card.queryByText(/thread-pool/)).toBeNull();
  expect(card.getByText("Falhou").className).toContain("text-failed");
  // O stack trace vira um resumo: a exceção e quantas linhas ficaram recolhidas.
  expect(card.getByText("com.x.DbException: sem conexão")).toBeTruthy();
  expect(card.getByText("+2 linhas")).toBeTruthy();
  expect(card.queryByText(/Db\.java/)).toBeNull();

  fireEvent.click(card.getByRole("button", { name: "Abrir o log de API em Serviços" }));
  expect(JSON.parse(localStorage.getItem("av.services.selected")!)).toBe("s1");
  fireEvent.click(card.getByRole("button", { name: "Parar API" }));
  await waitFor(() => expect(stop).toHaveBeenCalledWith("s1"));
});

test("o modo foco mostra um cartão na tela inteira e volta pelo botão ou pelo Esc", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "services").mockResolvedValue([service({})]);
  setup([base]);
  logSockets();

  fireEvent.click(await screen.findByRole("button", { name: "Focar em API" }));
  const wall = screen.getByRole("list", { name: "Mural ao vivo" });
  expect(within(wall).getAllByRole("listitem").filter((li) => li.getAttribute("aria-label"))).toHaveLength(1);
  expect(within(wall).getByRole("listitem", { name: "API" }).className).toContain("h-full");
  expect(screen.queryByRole("listitem", { name: "migrar o banco" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Voltar ao mural" }));
  expect(await screen.findByRole("listitem", { name: "migrar o banco" })).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Focar em migrar o banco" }));
  expect(screen.queryByRole("listitem", { name: "API" })).toBeNull();
  fireEvent.keyDown(screen.getByRole("listitem", { name: "migrar o banco" }), { key: "Escape" });
  expect(await screen.findByRole("listitem", { name: "API" })).toBeTruthy();
});

test("as faixas do mural recolhem e a escolha fica guardada", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "services").mockResolvedValue([service({})]);
  setup([base]);
  logSockets();

  const title = await screen.findByRole("button", { name: "1 serviço rodando" });
  expect(title.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(title);
  expect(title.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("listitem", { name: "API" })).toBeNull();
  expect(screen.getByRole("listitem", { name: "migrar o banco" })).toBeTruthy();
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.live.collapsed")!)).toEqual({ services: true }));

  fireEvent.click(screen.getByRole("button", { name: "1 tarefa ou sessão" }));
  expect(screen.queryByRole("listitem", { name: "migrar o banco" })).toBeNull();
  fireEvent.click(title);
  expect(await screen.findByRole("listitem", { name: "API" })).toBeTruthy();
});

test("o cartão do serviço mostra memória e CPU do grupo; com a preferência desligada, nem pede", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "services").mockResolvedValue([service({})]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  const usage = vi.spyOn(api, "resourceUsage").mockResolvedValue({
    daemon: { rss_bytes: 130_000_000, cpu_percent: 0.4 },
    services: { s1: { rss_bytes: 912_000_000, cpu_percent: 37.2, processes: 3 } },
    sampled_at: "2026-11-27T12:00:00Z",
  });
  setup([]);
  const card = within(await screen.findByRole("listitem", { name: "API" }));
  expect((await card.findByText(/^912\sMB · CPU 37%$/)).getAttribute("title")).toBe("Memória e CPU do grupo de processos");
  expect(usage).toHaveBeenCalled();
});

test("com o consumo dos serviços desligado, o mural não pede /usage", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", serviceUsage: false }));
  vi.spyOn(api, "services").mockResolvedValue([service({})]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  const usage = vi.spyOn(api, "resourceUsage");
  setup([]);
  const card = within(await screen.findByRole("listitem", { name: "API" }));
  expect(card.getByText("PID 4242")).toBeTruthy();
  expect(card.queryByText(/CPU/)).toBeNull();
  expect(usage).not.toHaveBeenCalled();
});

test("os subagents de uma sessão ficam numa faixa do cartão e, no foco, numa coluna com as linhas deles", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  setup([], [{ ...activeSessionDefaults,
    agent: "claude_code", id: "s1", cwd: "/projetos/loja", title: "Serviços no app", last_event_at: new Date().toISOString(),
    recent: [{ kind: "agent", text: "lançando os agents", at: null }],
    children: [
      { id: "c1", title: "Cores do log", model: "claude-opus-5-5", started_at: null, last_event_at: new Date().toISOString(),
        recent: [{ kind: "tool", text: "Bash cargo test", at: null }, { kind: "agent", text: "tudo passou", at: null }] },
      { id: "c2", title: null, model: null, started_at: null, last_event_at: new Date(Date.now() - 4 * 60_000).toISOString(), recent: [] },
    ],
  }]);

  const card = within(await screen.findByRole("listitem", { name: "Serviços no app" }));
  expect(card.getByRole("button", { name: "2 subagents" }).getAttribute("aria-expanded")).toBe("true");
  const first = within(card.getByRole("listitem", { name: "Cores do log" }));
  expect(first.getByRole("img", { name: "Trabalhando" })).toBeTruthy();
  expect(first.getByText("tudo passou")).toBeTruthy();
  expect(first.getByText("claude-opus-5-5")).toBeTruthy();
  expect(first.getByRole("link", { name: "Cores do log" }).getAttribute("href")).toContain("/sessions/claude_code/c1");
  const second = within(card.getByRole("listitem", { name: "Sessão sem título" }));
  expect(second.getByRole("img", { name: "Parado" })).toBeTruthy();
  expect(second.getByText("há 4 min")).toBeTruthy();

  // No foco, a faixa dá lugar à coluna, com as linhas de cada subagent.
  fireEvent.click(card.getByRole("button", { name: "Focar em Serviços no app" }));
  const focused = within(screen.getByRole("listitem", { name: "Serviços no app" }));
  expect(focused.queryByRole("button", { name: "2 subagents" })).toBeNull();
  const column = within(focused.getByRole("complementary", { name: "2 subagents" }));
  const panel = within(column.getByRole("listitem", { name: "Cores do log" }));
  // A fala do agent fica fora do bloco das ferramentas.
  const tool = panel.getByTitle("Bash cargo test");
  const said = panel.getByText("tudo passou");
  expect(tool.closest("li")!.contains(said)).toBe(false);
  expect(panel.getByText("tudo passou")).toBeTruthy();
  expect(within(column.getByRole("listitem", { name: "Sessão sem título" })).getByText("Sem linhas recentes para mostrar.")).toBeTruthy();
  expect(focused.getByText("lançando os agents")).toBeTruthy();
});

test("os hooks atualizam o estado de uma sessão no mural", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const session: ActiveSession = {
    ...activeSessionDefaults, agent: "codex", id: "sessao-hook", cwd: "/p",
    title: "Sessão do terminal", last_event_at: new Date().toISOString(), phase: "running",
  };
  const { active, sockets } = setup([], [session]);
  const card = within(await screen.findByRole("listitem", { name: "Sessão do terminal" }));
  expect(card.getByText("Em execução")).toBeTruthy();
  const socket = sockets.find((ws) => /\/ws(?:\?|$)/.test(ws.url))!;
  expect(socket).toBeDefined();
  for (const [count, hint] of [[1, "Em segundo plano: 1 subagent trabalhando"], [2, "Em segundo plano: 2 subagents trabalhando"]] as const) {
    active.mockResolvedValue([{ ...session, phase: "background", background_subagents: count }]);
    act(() => socket.emit({ kind: "sessions_changed", data: [{ agent: session.agent, id: session.id }] }));
    const label = await card.findByText(`Em segundo plano · ${count}`);
    expect(label.parentElement!.querySelector(".lucide-hourglass")).toBeTruthy();
    expect(label.parentElement!.querySelector(".animate-pulse")).toBeNull();
    expect(card.getByText(hint).className).toContain("sr-only");
    expect(card.queryByText("Em execução")).toBeNull();
  }
  for (const [phase, label] of [["waiting", "Aguardando prompt"], ["ended", "Encerrada"]] as const) {
    active.mockResolvedValue([{ ...session, phase }]);
    act(() => socket.emit({ kind: "sessions_changed", data: [{ agent: session.agent, id: session.id }] }));
    expect(await card.findByText(label)).toBeTruthy();
  }
});

test("prioriza a sessão rodando, compacta as esperas e permite fixar, filtrar e trocar de visão", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const local: ActiveSession = {
    ...activeSessionDefaults, agent: "codex", id: "a", cwd: "/p", title: "Primeira", phase: "waiting",
    last_event_at: new Date().toISOString(), started_at: new Date().toISOString(),
  };
  setup([], [local, { ...local, id: "b", title: "Segunda" }, { ...local, id: "c", phase: "running", title: "Em curso" }]);
  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  const cards = () => Array.from(wall.children).map((c) => c.getAttribute("aria-label"));
  expect(cards()).toEqual(["Em curso", "Primeira", "Segunda"]);
  expect(wall.querySelectorAll("[data-compact]")).toHaveLength(2);
  fireEvent.click(within(wall).getByRole("button", { name: "Fixar Primeira" }));
  expect(cards()[0]).toBe("Primeira");
  expect(wall.querySelectorAll("[data-compact]")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: /Executando 1/ }));
  expect(cards()).toEqual(["Em curso"]);
  fireEvent.click(screen.getByRole("radio", { name: "Lista" }));
  expect(wall.firstElementChild?.hasAttribute("data-compact")).toBe(true);
  expect(JSON.parse(localStorage.getItem("av.live.view")!)).toBe("list");
  fireEvent.click(screen.getByRole("button", { name: /Alertas 0/ }));
  fireEvent.click(screen.getByRole("button", { name: "Limpar filtros" }));
  expect(await screen.findByRole("button", { name: "Desafixar Primeira" })).toBeTruthy();
});

test("expande os comandos agrupados, formata Markdown e foca pela linha do tempo", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const at = new Date().toISOString();
  setup([], [{
    ...activeSessionDefaults, agent: "codex", id: "s", title: "Conferência", cwd: "/p", last_event_at: at,
    recent: [
      { kind: "agent", text: "Vou **validar** agora.", at },
      { kind: "tool", text: "Read /app/src/main.ts", at },
      { kind: "tool", text: "Bash pnpm vitest run", at },
    ],
  }]);
  const card = within(await screen.findByRole("listitem", { name: "Conferência" }));
  expect(card.getByText("validar").closest(".av-markdown")).toBeTruthy();
  fireEvent.click(card.getByRole("button", { name: /Executando testes/ }));
  expect(await card.findByText("Read /app/src/main.ts")).toBeTruthy();
  const history = within(screen.getByRole("region", { name: "Linha do tempo" }));
  fireEvent.click(history.getAllByRole("button")[0]);
  expect(screen.getByRole("listitem", { name: "Conferência" }).className).toContain("h-full");
});

test("combina projeto e agent sem perder a tarefa ao limpar os filtros", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  setup([base, { ...base, id: "fora", cwd: "/fora", prompt: "Outro projeto" }, { ...base, id: "claude", agent: "claude_code", prompt: "Outro agent" }], [], [{ id: "p1", name: "Projeto A", path: "/p", created_at: base.created_at }]);
  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  const agent = createAgent();
  const result = await agent.act({ steps: [
    { ref: "Filtrar o mural por projeto", action: "setValue", args: ["p1"] },
    { ref: "Filtrar o mural por agent", action: "setValue", args: ["codex"] },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(wall.children).toHaveLength(1));
  expect(within(wall).getByText("migrar o banco")).toBeTruthy();
});

test("o selo do Claude Desktop continua visível ao aguardar e a sessão tem um cartão só", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  setup([], [{ ...activeSessionDefaults, id: "desktop", agent: "claude_code", cwd: "/p", phase: "waiting",
    title: "Preparar ambiente", last_event_at: new Date().toISOString(), model: "opus",
    desktop: { model: "opus", effort: "medium", archived: false } }]);
  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  expect(wall.children).toHaveLength(1);
  const card = within(within(wall).getByRole("listitem", { name: "Preparar ambiente" }));
  expect(card.getByText("Claude Desktop")).toBeTruthy();
  expect(card.getByText("medium")).toBeTruthy();
  expect(card.getByText("Aguardando prompt")).toBeTruthy();
});

test("chats ativos e recém-terminados do Antigravity aparecem no mural com link para o chat", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const activeChat: Task = {
    ...base,
    id: "dddddddd-2222-3333-4444-555555555555",
    agent: "agy",
    chat: true,
    prompt: "o que este projeto faz?",
    status: "running",
  };
  const finishedChat: Task = {
    ...activeChat,
    id: "eeeeeeee-2222-3333-4444-555555555555",
    prompt: "conversa concluída",
    status: "completed",
    finished_at: new Date().toISOString(),
  };
  setup([]);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) =>
    filter?.chat ? [activeChat, finishedChat] : [],
  );
  const wall = await screen.findByRole("list", { name: "Mural ao vivo" });
  const card = within(within(wall).getByRole("listitem", { name: "o que este projeto faz?" }));
  expect(card.getByText("Chat")).toBeTruthy();
  expect(card.getByRole("link", { name: "o que este projeto faz?" }).getAttribute("href")).toContain(`/chat/${activeChat.id}`);
  const recent = within(await screen.findByRole("list", { name: "Terminadas há pouco" }));
  expect(recent.getByRole("link", { name: /conversa concluída/ }).getAttribute("href")).toContain(`/chat/${finishedChat.id}`);
});
