import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, ApiError, type Bot, type Project, type Schedule, type Task } from "@/api";
import { keys } from "@/lib/daemon/cache";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = "2026-12-01T10:00:00Z";

const projects: Project[] = [
  { id: "p-api", name: "api", path: "/src/api", created_at: now },
  { id: "p-docs", name: "docs", path: "/src/docs", created_at: now },
];

const revisor: Bot = {
  id: "b1",
  name: "Revisor",
  description: "Revisa todo PR novo.",
  avatar: { kind: "art", id: "owl" },
  preset_id: null,
  instructions: "Você revisa PRs.",
  home_project: "p-api",
  triggers: [],
  paused: false,
  link_ids: [],
  links: [],
  created_at: now,
  updated_at: now,
};

const relatorio: Bot = { ...revisor, id: "b2", name: "Relatório", avatar: null, home_project: "p-docs", instructions: "" };

const task = (id: string, prompt: string, meta: Record<string, string>): Task => ({
  ...taskDefaults,
  id,
  prompt,
  status: "running",
  agent: "claude_code",
  cwd: "/src/api",
  created_at: now,
  started_at: now,
  meta,
} as unknown as Task);

const fromPull = task("t-pull", "Revise o PR 42", {
  "bot.id": "b1", "bot.name": "Revisor", "bot.source": "pull_opened", "bot.pull": "https://github.com/acme/api/pull/42",
});
const fromSchedule = task("t-agenda", "Relatório de hoje", {
  "bot.id": "b2", "bot.name": "Relatório", "bot.source": "schedule", "schedule.id": "s1", "schedule.name": "Diário",
});
const plain = task("t-comum", "Corrija o login", {});

const daily: Schedule = {
  id: "s1",
  name: "Diário",
  enabled: true,
  recurrence: { every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] },
  target: { kind: "bot", bot_id: "b1", prompt: "" },
  catch_up: false,
  skip_if_running: true,
  next_run: "2026-12-02T12:00:00Z",
  last_run: null,
  last_task: null,
  last_status: null,
  last_error: null,
  created_at: now,
  updated_at: now,
};

function setupDaemon({ tasks = [fromPull, fromSchedule, plain], bots = [revisor, relatorio], schedules = [daily] }: {
  tasks?: Task[];
  bots?: Bot[];
  schedules?: Schedule[];
} = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "task").mockImplementation(async (id) => tasks.find((t) => t.id === id) ?? fromPull);
  vi.spyOn(api, "taskTree").mockImplementation(async (id) => tasks.filter((t) => t.id === id));
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "bots").mockResolvedValue(bots);
  vi.spyOn(api, "botRuns").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([]);
  vi.spyOn(api, "schedules").mockResolvedValue(schedules);
  vi.spyOn(api, "schedulePreview").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a tarefa aberta por um PR mostra o selo do bot no cabeçalho, com link para as execuções dele", async () => {
  setupDaemon();
  const router = renderApp("/tasks/t-pull");
  const badge = await screen.findByRole("link", { name: "Aberta pelo bot Revisor: PR #42 aberto" });
  expect(badge.textContent).toContain("PR #42 aberto");
  expect(badge.querySelector("[data-av-avatar]")).toBeTruthy();
  fireEvent.click(badge);
  await waitFor(() => expect(router.state.location.pathname).toBe("/bots/b1"));
  expect(router.state.location.search).toMatchObject({ tab: "runs" });
});

test("a tarefa de um agendamento leva aos agendamentos, e os detalhes dizem quem a abriu", async () => {
  setupDaemon();
  const router = renderApp("/tasks/t-agenda");
  const badge = await screen.findByRole("link", { name: "Aberta pelo bot Relatório: Agendamento Diário" });
  const details = screen.queryByRole("complementary", { name: "Detalhes da conversa" })
    ?? (fireEvent.click(screen.getByRole("button", { name: "Mostrar detalhes" })), await screen.findByRole("complementary", { name: "Detalhes da conversa" }));
  const panel = within(details);
  expect(await panel.findByRole("link", { name: "Relatório" })).toBeTruthy();
  expect(panel.getByText("Aberta por")).toBeTruthy();
  fireEvent.click(badge);
  await waitFor(() => expect(router.state.location.pathname).toBe("/schedules"));
});

test("a lateral marca com o rosto do bot só as tarefas abertas por ele", async () => {
  setupDaemon();
  renderApp("/tasks/t-comum");
  await screen.findByRole("heading", { name: "Corrija o login" });
  const marks = await waitFor(() => {
    const found = document.querySelectorAll("[data-bot-mark]");
    expect(found.length).toBeGreaterThanOrEqual(2);
    return found;
  });
  const titles = [...marks].map((mark) => mark.getAttribute("title"));
  expect(titles).toContain("Aberta pelo bot Revisor: PR #42 aberto");
  expect(titles).toContain("Aberta pelo bot Relatório: Agendamento Diário");
  expect(screen.queryByRole("link", { name: /Aberta pelo bot/ })).toBeNull();
});

test("Novo trabalho → Pedir a um bot… pergunta o bot, com o rosto de cada um", async () => {
  setupDaemon();
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(fromPull);
  const router = renderApp("/tasks/t-comum");
  await screen.findByRole("heading", { name: "Corrija o login" });
  await waitFor(() => expect(screen.getByRole("button", { name: "Novo trabalho" })).toHaveProperty("disabled", false));
  fireEvent.click(screen.getByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Pedir a um bot…" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir ao bot" }));
  expect(await dialog.findByText("Bot")).toBeTruthy();
  const picked = await agent.act({
    steps: [
      { ref: "Bot", action: "setValue", args: ["Revisor"] },
      { ref: "Pedido", action: "setValue", args: ["Revise o PR 42"] },
    ],
  });
  expect(picked.ok, picked.error?.message).toBe(true);
  fireEvent.click(await dialog.findByRole("button", { name: "Pedir" }));
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", expect.objectContaining({ prompt: "Revise o PR 42", source: "manual", client_ref: expect.stringMatching(/^ask-/) })));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/t-pull"));
});

test("no Delegar, “ou peça a um bot” leva o texto já escrito para o pedido ao bot", async () => {
  setupDaemon({ bots: [revisor] });
  renderApp("/tasks/t-comum");
  await screen.findByRole("heading", { name: "Corrija o login" });
  await waitFor(() => expect(screen.getByRole("button", { name: "Novo trabalho" })).toHaveProperty("disabled", false));
  fireEvent.click(screen.getByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const delegate = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  fireEvent.input(delegate.getByRole("textbox", { name: "Instruções" }), { target: { value: "Atualize o changelog" } });
  fireEvent.click(await delegate.findByRole("button", { name: "ou peça a um bot" }));
  const ask = within(await screen.findByRole("dialog", { name: "Pedir a Revisor" }));
  expect((ask.getByRole("textbox", { name: "Pedido" }) as HTMLTextAreaElement).value).toBe("Atualize o changelog");
  expect(screen.queryByRole("dialog", { name: "Delegar tarefa" })).toBeNull();
});

test("a visão do projeto mostra os bots e agendamentos dele, com Pedir e Novo agendamento já apontados", async () => {
  setupDaemon();
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(fromPull);
  renderApp("/projects/p-api");
  const section = within(await screen.findByRole("region", { name: "Bots e agendamentos deste projeto" }));
  const bots = within(await section.findByRole("list", { name: "Bots" }));
  expect(bots.getByRole("link", { name: "Revisor" })).toBeTruthy();
  expect(bots.getByText("roda aqui")).toBeTruthy();
  // O bot do docs não toca o api.
  expect(bots.queryByText("Relatório")).toBeNull();
  const schedules = within(section.getByRole("list", { name: "Agendamentos" }));
  expect(schedules.getByRole("link", { name: "Diário" })).toBeTruthy();
  expect(schedules.getByText(/Dias úteis às 09:00/)).toBeTruthy();

  fireEvent.click(bots.getByRole("button", { name: "Pedir a Revisor" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir a Revisor" }));
  fireEvent.change(dialog.getByRole("textbox", { name: "Pedido" }), { target: { value: "Revise a API" } });
  fireEvent.click(dialog.getByRole("button", { name: "Pedir" }));
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", expect.objectContaining({ prompt: "Revise a API", source: "manual", client_ref: expect.stringMatching(/^ask-/) })));
});

test("Novo agendamento na visão do projeto começa com uma tarefa nele", async () => {
  setupDaemon({ schedules: [] });
  renderApp("/projects/p-docs");
  const section = within(await screen.findByRole("region", { name: "Bots e agendamentos deste projeto" }));
  fireEvent.click(await section.findByRole("button", { name: "Novo agendamento" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));
  expect(await dialog.findByText("docs")).toBeTruthy();
});

test("Todas as tarefas filtra as abertas por bot", async () => {
  setupDaemon();
  renderApp("/tasks");
  await screen.findByRole("link", { name: "Corrija o login" });
  const chosen = await agent.act({ steps: [{ ref: "Aberta por", action: "setValue", args: ["Qualquer bot"] }] });
  expect(chosen.ok, chosen.error?.message).toBe(true);
  await waitFor(() => expect(screen.queryByRole("link", { name: "Corrija o login" })).toBeNull());
  expect(screen.getByRole("link", { name: "Revise o PR 42" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Relatório de hoje" })).toBeTruthy();

  const one = await agent.act({ steps: [{ ref: "Aberta por", action: "setValue", args: ["Relatório"] }] });
  expect(one.ok, one.error?.message).toBe(true);
  await waitFor(() => expect(screen.queryByRole("link", { name: "Revise o PR 42" })).toBeNull());
  expect(screen.getByRole("link", { name: "Relatório de hoje" })).toBeTruthy();
});

test("com ?bot=any e nenhuma tarefa de bot carregada, o filtro Aberta por continua à vista", async () => {
  setupDaemon({ tasks: [plain] });
  renderApp("/tasks?bot=any");
  const filter = await screen.findByRole("combobox", { name: "Aberta por" });
  expect(filter.textContent).toContain("Qualquer bot");
});

test("bot apagado: o selo leva às tarefas dele, e a tela do bot diz que ele foi apagado sem ficar consultando", async () => {
  setupDaemon({ bots: [relatorio] });
  vi.spyOn(api, "bot").mockRejectedValue(new ApiError("bot não encontrado", 404, "bot_not_found"));
  const router = renderApp("/tasks/t-pull");
  const badge = await screen.findByRole("link", { name: "Aberta pelo bot Revisor: PR #42 aberto" });
  await waitFor(() => expect(badge.getAttribute("href")).toBe("/tasks?bot=b1"));
  fireEvent.click(badge);
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks"));
  expect(router.state.location.search).toMatchObject({ bot: "b1" });

  await router.navigate({ to: "/bots/$botId", params: { botId: "b1" } });
  expect(await screen.findByRole("heading", { name: "Este bot foi apagado" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Todos os bots" }).getAttribute("href")).toBe("/bots");
  expect(screen.getByRole("link", { name: "Ver as tarefas dele" }).getAttribute("href")).toBe("/tasks?bot=b1");
  expect(api.botRuns).not.toHaveBeenCalledWith("b1");
});

test("bot apagado com a tela dele aberta: a releitura para de pedir as execuções", async () => {
  setupDaemon();
  const read = vi.spyOn(api, "bot").mockResolvedValue(revisor);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/bots/b1"] }))} /></QueryClientProvider>);
  await waitFor(() => expect(client.getQueryCache().find({ queryKey: keys.botRuns("b1") })?.isActive()).toBe(true));
  read.mockRejectedValue(new ApiError("bot não encontrado", 404, "bot_not_found"));
  await act(() => client.refetchQueries({ queryKey: keys.bot("b1") }));
  expect(await screen.findByRole("heading", { name: "Este bot foi apagado" })).toBeTruthy();
  expect(client.getQueryCache().find({ queryKey: keys.botRuns("b1") })?.isActive()).toBe(false);
});
