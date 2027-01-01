import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, ApiError, type Bot, type BotLink, type BotSummary, type LinkSummary, type PluginInfo, type Project, type Schedule, type ScheduleInput, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { keys } from "@/lib/daemon";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = "2026-12-01T10:00:00Z";

const projects: Project[] = [
  { id: "p-api", name: "api", path: "/src/api", created_at: now },
  { id: "p-docs", name: "docs", path: "/src/docs", created_at: now },
];

const link: BotLink = {
  id: "l1",
  name: "",
  from_project: "p-api",
  to_project: "p-docs",
  role: "portal",
  read: ["content/**/*.md"],
  edit: "propose",
  ceiling: "full",
  instructions: "",
};

const bot: Bot = {
  id: "b1",
  name: "Revisor",
  description: "Revisa todo PR novo.",
  avatar: null,
  preset_id: null,
  instructions: "Você revisa PRs.",
  home_project: "p-api",
  triggers: [{ id: "t1", event: "pull_opened", enabled: true, action: "run", prompt: "Revise {{pull.url}}" }],
  paused: false,
  link_ids: ["l1"],
  links: [link],
  created_at: now,
  updated_at: now,
};

const run = {
  ...taskDefaults,
  id: "t9",
  status: "running",
  prompt: "Revise o PR 42",
  title: "Revisor: Revise o PR 42",
  agent: "claude_code",
  cwd: "/src/api",
  created_at: now,
  started_at: now,
  finished_at: null,
  meta: { "bot.id": "b1", "bot.source": "schedule" },
  cost_usd: 0.42,
} as unknown as Task;

function setupDaemon({ bots = [bot], links = [{ link, bots: [{ id: "b1", name: "Revisor" }] }] }: {
  bots?: Bot[];
  links?: LinkSummary[];
} = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "bots").mockResolvedValue(bots);
  vi.spyOn(api, "bot").mockImplementation(async (id) => bots.find((b) => b.id === id) ?? bot);
  vi.spyOn(api, "botSummaries").mockResolvedValue(bots.map((b): BotSummary => ({
    bot: b, running: 2, last_run: now, next_schedule: null, recent: [],
  })));
  vi.spyOn(api, "botRuns").mockResolvedValue([run]);
  vi.spyOn(api, "botEvents").mockResolvedValue([]);
  vi.spyOn(api, "links").mockResolvedValue(links);
  vi.spyOn(api, "schedules").mockResolvedValue([]);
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

test("sem bots, a tela explica o que é um bot e o modelo abre o assistente que termina num resumo em frases", async () => {
  setupDaemon({ bots: [] });
  const create = vi.spyOn(api, "createBot").mockImplementation(async (input) => ({ ...bot, ...input, id: "b2" } as Bot));
  const router = renderApp("/bots");
  const steps = within(await screen.findByRole("list", { name: "Como um bot funciona" }));
  expect(steps.getByText("Crie o bot")).toBeTruthy();
  expect(steps.getByText("Vincule projetos")).toBeTruthy();
  expect(steps.getByText("Escolha quando ele age")).toBeTruthy();
  expect(steps.getByText("Acompanhe")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: /^Revisor de PR/ }));
  const wizard = within(await screen.findByRole("dialog", { name: "Novo bot" }));
  expect((wizard.getByRole("textbox", { name: "Nome" }) as HTMLInputElement).value).toBe("Revisor de PR");
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  expect((await wizard.findByRole("textbox", { name: "Missão" }) as HTMLTextAreaElement).value).toMatch(/^Você revisa PRs/);
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));

  // Vínculos: o que já existe, com quem mais usa.
  const use = await wizard.findByRole("checkbox", { name: "Usar api → docs" });
  expect(wizard.getByText("Também usado por Revisor.")).toBeTruthy();
  fireEvent.click(use);
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));

  // Gatilhos: o pedido direto sempre vale; o do modelo já vem com o pedido e as variáveis do PR.
  expect(await wizard.findByText("Quando você pede")).toBeTruthy();
  expect(wizard.getByText(/O que já aconteceu não dispara/)).toBeTruthy();
  const trigger = within(wizard.getByRole("listitem", { name: "Gatilho 1" }));
  expect((trigger.getByRole("textbox", { name: "Pedido" }) as HTMLTextAreaElement).value).toBe("Revise o PR {{pull.url}} ({{pull.title}}).");
  // As variáveis passam a ser as da tarefa que falhou.
  fireEvent.click(trigger.getByRole("combobox", { name: "Quando" }));
  fireEvent.click(await screen.findByRole("option", { name: "Uma tarefa falha" }));
  expect(await trigger.findByText(/\{\{task\.error\}\}/)).toBeTruthy();
  fireEvent.click(trigger.getByRole("combobox", { name: "Quando" }));
  fireEvent.click(await screen.findByRole("option", { name: "Um PR é aberto" }));
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));

  const summary = within(await wizard.findByRole("list", { name: "Resumo" }));
  expect(summary.getByText("Sempre que você pedir, o bot Revisor de PR roda o pedido como uma tarefa.")).toBeTruthy();
  expect(summary.getByText("Quando um PR for aberto em api, o bot Revisor de PR abre uma tarefa com o pedido “Revise o PR {{pull.url}} ({{pull.title}}).”.")).toBeTruthy();

  fireEvent.click(wizard.getByRole("button", { name: "Criar bot" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0]![0]).toMatchObject({
    name: "Revisor de PR",
    link_ids: ["l1"],
    triggers: [{ event: "pull_opened", action: "run", enabled: true, prompt: "Revise o PR {{pull.url}} ({{pull.title}})." }],
  });
  await waitFor(() => expect(router.state.location.pathname).toBe("/bots/b2"));
});

test("gatilho de plugin: escolhe o evento, e o plugin que sumiu fica com o aviso", async () => {
  const sentry = { id: "sentry", status: "enabled", enabled: true, manifest: { id: "sentry", name: "Sentry", contributes: {
    events: false, tools: false, triggers: [{ id: "alerta", label: "Alerta novo" }, { id: "queda", label: "Queda" }] } } } as unknown as PluginInfo;
  const lost = { id: "t2", event: "plugin_event" as const, enabled: true, action: "run" as const, prompt: "", source: { plugin: "antigo", trigger: "x" } };
  setupDaemon({ bots: [{ ...bot, triggers: [...bot.triggers!, lost] }] });
  vi.spyOn(api, "plugins").mockResolvedValue([sentry]);
  const save = vi.spyOn(api, "updateBot").mockImplementation(async (_, input) => ({ ...bot, ...input } as Bot));
  renderApp("/bots");
  await screen.findByText("Revisor");
  act(() => runAction("bots.new", { botId: "b1", step: "triggers" }));
  const wizard = within(await screen.findByRole("dialog"));
  const second = within(await wizard.findByRole("listitem", { name: "Gatilho 2" }));
  expect(await second.findByText(/o gatilho espera por ele/)).toBeTruthy();
  const first = within(wizard.getByRole("listitem", { name: "Gatilho 1" }));
  fireEvent.click(first.getByRole("combobox", { name: "Quando" }));
  fireEvent.click(await screen.findByRole("option", { name: "Um plugin avisa de um evento" }));
  expect(await first.findByText(/\{\{event\.body\}\}/)).toBeTruthy();
  fireEvent.click(first.getByRole("combobox", { name: "Evento do plugin" }));
  fireEvent.click(await screen.findByRole("option", { name: "Sentry: Queda" }));
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  fireEvent.click(await wizard.findByRole("button", { name: /^Salvar/ }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0]![1].triggers).toMatchObject([
    { id: "t1", event: "plugin_event", source: { plugin: "sentry", trigger: "queda" } }, { id: "t2", source: { plugin: "antigo", trigger: "x" } },
  ]);
});

test("gatilho que roda um workflow: as entradas aceitam as variáveis do evento", async () => {
  setupDaemon({ bots: [bot] });
  vi.spyOn(api, "workflows").mockResolvedValue([{ name: "revisar", title: "Revisar PR", steps: 2, permission: "read-only", errors: [],
    inputs: [{ id: "pr", prompt: "Qual PR", type: "string", required: true, choices: [] }] }]);
  const save = vi.spyOn(api, "updateBot").mockImplementation(async (_, input) => ({ ...bot, ...input } as Bot));
  renderApp("/bots");
  await screen.findByText("Revisor");
  act(() => runAction("bots.new", { botId: "b1", step: "triggers" }));
  const wizard = within(await screen.findByRole("dialog"));
  const trigger = within(await wizard.findByRole("listitem", { name: "Gatilho 1" }));
  fireEvent.click(trigger.getByRole("radio", { name: "Roda um workflow" }));
  expect(trigger.queryByRole("textbox", { name: "Pedido" })).toBeNull();
  fireEvent.click(trigger.getByRole("combobox", { name: "Workflow" }));
  fireEvent.click(await screen.findByRole("option", { name: "Revisar PR" }));
  expect(await trigger.findByText(/\{\{pull\.number\}\}/)).toBeTruthy();
  fireEvent.change(trigger.getByRole("textbox", { name: "Qual PR" }), { target: { value: "{{pull.number}}" } });
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  expect(await wizard.findByText(/o workflow revisar roda/)).toBeTruthy();
  fireEvent.click(wizard.getByRole("button", { name: /^Salvar/ }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0]![1].triggers).toMatchObject([{ id: "t1", action: "workflow", workflow: { name: "revisar", inputs: { pr: "{{pull.number}}" } } }]);
});

test("o modelo de relatório diário cria o agendamento do bot depois de salvar", async () => {
  setupDaemon({ bots: [] });
  vi.spyOn(api, "createBot").mockImplementation(async (input) => ({ ...bot, ...input, id: "b3" } as Bot));
  const schedule = vi.spyOn(api, "createSchedule").mockImplementation(async (input) => ({
    ...input, id: "s1", enabled: true, catch_up: false, skip_if_running: true,
    next_run: null, last_run: null, last_task: null, last_status: null, last_error: null, created_at: now, updated_at: now,
  }));
  renderApp("/bots");
  fireEvent.click(await screen.findByRole("button", { name: /^Relatório diário/ }));
  const wizard = within(await screen.findByRole("dialog", { name: "Novo bot" }));
  for (let i = 0; i < 3; i++) fireEvent.click(await wizard.findByRole("button", { name: "Continuar" }));
  expect(await wizard.findByText(/Dias úteis às 09:00/)).toBeTruthy();
  expect(wizard.getByText("Os agendamentos tracejados são criados quando você salvar o bot.")).toBeTruthy();
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  expect(await wizard.findByText("Dias úteis às 09:00, o bot Relatório diário roda com o pedido “Escreva o relatório de hoje.”.")).toBeTruthy();
  fireEvent.click(wizard.getByRole("button", { name: "Criar bot" }));
  await waitFor(() => expect(schedule).toHaveBeenCalledTimes(1));
  expect(schedule.mock.calls[0]![0]).toMatchObject({
    recurrence: { every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] },
    target: { kind: "bot", bot_id: "b3", prompt: "Escreva o relatório de hoje." },
  });
});

test("a lista de bots mostra o estado de cada um", async () => {
  setupDaemon();
  renderApp("/bots");
  const card = within(await screen.findByRole("listitem", { name: "Revisor" }));
  expect(card.getByText("2 rodando")).toBeTruthy();
  expect(card.getByText("Revisa todo PR novo.")).toBeTruthy();
  expect(card.getByText("nenhum")).toBeTruthy();
});

test("pedir ao bot abre a tarefa da execução", async () => {
  setupDaemon();
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(run);
  vi.spyOn(api, "task").mockResolvedValue(run);
  vi.spyOn(api, "events").mockResolvedValue([]);
  const router = renderApp("/bots/b1");
  expect(await screen.findByRole("heading", { name: "Revisor" })).toBeTruthy();
  // Visão geral: o que o bot faz em frases e o vínculo explicado.
  expect(screen.getByText("Quando um PR for aberto em api, o bot Revisor abre uma tarefa com o pedido “Revise {{pull.url}}”.")).toBeTruthy();
  expect(screen.getByText(/Lê content\/\*\*\/\*\.md em docs\./)).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Pedir ao bot" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir a Revisor" }));
  expect(dialog.getByText("Padrão: api. Os projetos vinculados vêm primeiro.")).toBeTruthy();
  const typed = await agent.act({ steps: [{ ref: "Pedido", action: "setValue", args: ["Revise o PR 42"] }] });
  expect(typed.ok, typed.error?.message).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Pedir" }));
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", { prompt: "Revise o PR 42", source: "manual", client_ref: expect.stringMatching(/^ask-[0-9a-f-]+$/) }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/t9"));
});

test("o bot criado fora do app, com ele aberto, já abre o pedido nele em vez de “Escolha um bot”", async () => {
  const known = [bot, { ...bot, id: "b2", name: "Relatório" }];
  setupDaemon({ bots: known });
  let receive: ((m: { data: string }) => void) | undefined;
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (m: { data: string }) => void;
    constructor() {
      queueMicrotask(() => this.onopen?.());
      receive = (m) => this.onmessage?.(m);
    }
    send() {}
    close() {}
  });
  // Como no app: a lista lida não vence sozinha, só com um aviso do daemon.
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  client.setQueryData(keys.bots, known);
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/bots"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByRole("button", { name: "Pedir a Relatório" });
  await waitFor(() => expect(client.isFetching()).toBe(0));

  const all = [...known, { ...bot, id: "b3", name: "Release AV", links: [], link_ids: [] }];
  vi.mocked(api.bots).mockResolvedValue(all);
  vi.mocked(api.botSummaries).mockResolvedValue(all.map((b): BotSummary => ({ bot: b, running: 0, last_run: null, next_schedule: null, recent: [] })));
  // A lista já lida, sem o bot novo: a do `@` da conversa e a do diálogo.
  act(() => { client.setQueryData(keys.bots, known); });
  act(() => receive?.({ data: JSON.stringify({ kind: "bots_changed" }) }));

  fireEvent.click(await screen.findByRole("button", { name: "Pedir a Release AV" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir a Release AV" }));
  expect(dialog.getByRole("button", { name: "Pedir" })).toHaveProperty("disabled", false);
});

test("pela paleta, Pedir ao bot… pergunta qual bot quando há mais de um", async () => {
  setupDaemon({ bots: [bot, { ...bot, id: "b2", name: "Relatório" }] });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  expect(runAction("bots.run")).toBe(true);
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir ao bot" }));
  expect(await dialog.findByText("Bot")).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Pedir" })).toHaveProperty("disabled", true);
});

test("a aba Execuções mostra a origem, o estado e o custo de cada tarefa do bot", async () => {
  setupDaemon();
  renderApp("/bots/b1?tab=runs");
  const list = within(await screen.findByRole("list", { name: "Execuções" }));
  expect(list.getByRole("link", { name: "Revisor: Revise o PR 42" })).toBeTruthy();
  expect(list.getByText("agenda")).toBeTruthy();
  expect(list.getByText("Rodando")).toBeTruthy();
  expect(list.getByText(/0,42/)).toBeTruthy();
  expect(screen.queryByRole("tab", { name: "Pedidos de PR" })).toBeNull();
});

test("a visão geral mostra os números das últimas execuções", async () => {
  setupDaemon();
  vi.spyOn(api, "botRuns").mockResolvedValue([
    run,
    { ...run, id: "t2", status: "completed", cost_usd: 0.58, parent_id: "conversa", meta: { "bot.id": "b1", "bot.source": "manual" } },
    { ...run, id: "t3", status: "failed", cost_usd: null, meta: { "bot.id": "b1", "bot.source": "pull_opened" } },
  ] as Task[]);
  renderApp("/bots/b1");
  const block = within((await screen.findByRole("heading", { name: "Números" })).closest("section")!);
  expect(await block.findByText("Execuções")).toBeTruthy();
  expect(block.getByText("50%")).toBeTruthy();
  expect(block.getByText(/0,50/)).toBeTruthy();
  expect(block.getByText("1 de uma conversa ou tarefa · 1 agendada · 1 por evento")).toBeTruthy();
});

test("vínculos: as permissões em frases e o apagar desligado num vínculo em uso", async () => {
  setupDaemon();
  const remove = vi.spyOn(api, "deleteLink").mockRejectedValue(new ApiError("vínculo em uso por: Revisor", 409, "link_in_use"));
  renderApp("/links");
  const card = within(await screen.findByRole("listitem", { name: "api → docs" }));
  expect(card.getByText("Propõe edições em docs; você decide quando começar.")).toBeTruthy();
  expect(card.getByRole("link", { name: "Revisor" })).toBeTruthy();
  fireEvent.click(card.getByRole("button", { name: "Apagar api → docs" }));
  const confirm = within(await screen.findByRole("alertdialog", { name: "Apagar api → docs?" }));
  expect(confirm.getByRole("button", { name: "Apagar vínculo" })).toHaveProperty("disabled", true);
  expect(confirm.getByText("Usado por: Revisor; tire dos bots antes.")).toBeTruthy();
  expect(remove).not.toHaveBeenCalled();
});

test("novo vínculo: o editor explica o que o bot poderá fazer e salva", async () => {
  setupDaemon({ links: [] });
  const create = vi.spyOn(api, "createLink").mockImplementation(async (input) => ({ ...input, id: "l9" }) as BotLink);
  renderApp("/links");
  expect(await screen.findByText(/Nenhum vínculo ainda/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Novo vínculo" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo vínculo" }));
  await waitFor(() => expect(api.projects).toHaveBeenCalled());
  const chosen = await agent.act({
    steps: [
      { ref: "Projeto de origem", action: "setValue", args: ["api"] },
      { ref: "Projeto de destino", action: "setValue", args: ["docs"] },
    ],
  });
  expect(chosen.ok, chosen.error?.message).toBe(true);
  const summary = within(await dialog.findByRole("region", { name: "Em resumo" }));
  expect(summary.getByText("Mudanças em api podem afetar docs.")).toBeTruthy();
  expect(summary.getByText("Lê qualquer arquivo de docs.")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Salvar vínculo" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0]![0]).toMatchObject({ from_project: "p-api", to_project: "p-docs", edit: "propose", name: "" });
});

test("Ctrl+Enter de novo enquanto o pedido vai não abre uma segunda execução", async () => {
  setupDaemon();
  let resolve: (task: Task) => void = () => undefined;
  const runBot = vi.spyOn(api, "runBot").mockImplementation(() => new Promise<Task>((r) => { resolve = r; }));
  vi.spyOn(api, "task").mockResolvedValue(run);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderApp("/bots/b1");
  fireEvent.click(await screen.findByRole("button", { name: "Pedir ao bot" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Pedir a Revisor" }));
  const field = dialog.getByRole("textbox", { name: "Pedido" });
  fireEvent.input(field, { target: { value: "Revise o PR 42" } });
  fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  await waitFor(() => expect(runBot).toHaveBeenCalledTimes(1));
  fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  fireEvent.click(dialog.getByRole("button", { name: /Pedir|Enviando/ }));
  expect(runBot).toHaveBeenCalledTimes(1);
  resolve(run);
});

test("bot novo: se um agendamento falha, a nova tentativa muda o bot já criado e só manda o que faltou", async () => {
  setupDaemon({ bots: [] });
  const create = vi.spyOn(api, "createBot").mockImplementation(async (input) => ({ ...bot, ...input, id: "b3" } as Bot));
  const update = vi.spyOn(api, "updateBot").mockImplementation(async (id, input) => ({ ...bot, ...input, id } as Bot));
  const stored = (input: ScheduleInput, id: string): Schedule => ({
    ...input, id, enabled: true, catch_up: false, skip_if_running: true,
    next_run: null, last_run: null, last_task: null, last_status: null, last_error: null, created_at: now, updated_at: now,
  });
  const schedule = vi.spyOn(api, "createSchedule")
    .mockImplementationOnce(async (input) => stored(input, "s1"))
    .mockRejectedValueOnce(new ApiError("falhou", 500))
    .mockImplementation(async (input) => stored(input, "s3"));
  const router = renderApp("/bots");
  fireEvent.click(await screen.findByRole("button", { name: /^Relatório diário/ }));
  const wizard = within(await screen.findByRole("dialog", { name: "Novo bot" }));
  for (let i = 0; i < 3; i++) fireEvent.click(await wizard.findByRole("button", { name: "Continuar" }));
  // Um segundo agendamento em rascunho, além do que veio do modelo.
  fireEvent.click(await wizard.findByRole("button", { name: "Novo agendamento" }));
  const editor = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));
  fireEvent.click(editor.getByRole("button", { name: "Adicionar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo agendamento" })).toBeNull());
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  fireEvent.click(await wizard.findByRole("button", { name: "Criar bot" }));
  expect(await wizard.findByText("falhou")).toBeTruthy();
  expect(create).toHaveBeenCalledTimes(1);
  expect(schedule).toHaveBeenCalledTimes(2);

  fireEvent.click(wizard.getByRole("button", { name: "Criar bot" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/bots/b3"));
  expect(create).toHaveBeenCalledTimes(1);
  expect(update).toHaveBeenCalledWith("b3", expect.objectContaining({ name: "Relatório diário" }));
  expect(schedule).toHaveBeenCalledTimes(3);
  expect(schedule.mock.calls[2]![0].name).toBe(schedule.mock.calls[1]![0].name);
});

test("preset apagado: a tela avisa e pausar manda o bot sem a referência que sumiu", async () => {
  setupDaemon({ bots: [{ ...bot, preset_id: "pr-apagado" }] });
  const update = vi.spyOn(api, "updateBot").mockImplementation(async (id, input) => ({ ...bot, ...input, id } as Bot));
  renderApp("/bots/b1");
  expect(await screen.findByText(/O preset do bot foi apagado; escolha outro/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Pausar" }));
  await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
  const input = update.mock.calls[0]![1];
  expect(input.paused).toBe(true);
  expect("preset_id" in input).toBe(false);
  expect(input.home_project).toBe("p-api");
});

test("bot novo: editar o agendamento que falhou o mantém em rascunho, e ele é criado uma vez só", async () => {
  setupDaemon({ bots: [] });
  vi.spyOn(api, "createBot").mockImplementation(async (input) => ({ ...bot, ...input, id: "b3" } as Bot));
  vi.spyOn(api, "updateBot").mockImplementation(async (id, input) => ({ ...bot, ...input, id } as Bot));
  const schedule = vi.spyOn(api, "createSchedule").mockRejectedValueOnce(new ApiError("falhou", 500))
    .mockImplementation(async (input) => ({ ...input, id: "s1" }) as Schedule);
  const router = renderApp("/bots");
  fireEvent.click(await screen.findByRole("button", { name: /^Relatório diário/ }));
  const wizard = within(await screen.findByRole("dialog", { name: "Novo bot" }));
  for (let i = 0; i < 4; i++) fireEvent.click(await wizard.findByRole("button", { name: "Continuar" }));
  fireEvent.click(await wizard.findByRole("button", { name: "Criar bot" }));
  expect(await wizard.findByText("falhou")).toBeTruthy();
  // O bot já existe: sair não o descarta.
  fireEvent.click(wizard.getByRole("button", { name: "Cancelar" }));
  const leave = within(await screen.findByRole("alertdialog", { name: "Sair sem terminar Relatório diário?" }));
  fireEvent.click(leave.getByRole("button", { name: "Continuar editando" }));

  fireEvent.click(wizard.getByRole("button", { name: /Gatilhos/ }));
  fireEvent.click(await wizard.findByRole("button", { name: /^Editar / }));
  const editor = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));
  fireEvent.input(editor.getByRole("textbox", { name: "Nome" }), { target: { value: "Resumo" } });
  fireEvent.click(editor.getByRole("button", { name: "Adicionar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo agendamento" })).toBeNull());
  expect(schedule).toHaveBeenCalledTimes(1);
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  fireEvent.click(await wizard.findByRole("button", { name: "Criar bot" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/bots/b3"));
  expect(schedule).toHaveBeenCalledTimes(2);
  expect(schedule.mock.calls[1]![0]).toMatchObject({ name: "Resumo", target: { bot_id: "b3" } });
});

test("gatilho que roda um workflow sem dizer qual volta ao passo dele, sem gravar o bot", async () => {
  setupDaemon();
  vi.spyOn(api, "workflows").mockResolvedValue([]);
  const update = vi.spyOn(api, "updateBot").mockImplementation(async (id, input) => ({ ...bot, ...input, id } as Bot));
  renderApp("/bots/b1");
  fireEvent.click(await screen.findByRole("button", { name: "Editar" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Editar Revisor" }));
  fireEvent.click(wizard.getByRole("button", { name: /Gatilhos/ }));
  fireEvent.click(await wizard.findByRole("radio", { name: /workflow/i }));
  fireEvent.click(wizard.getByRole("button", { name: "Continuar" }));
  fireEvent.click(await wizard.findByRole("button", { name: /^Salvar/ }));
  expect((await wizard.findByText("Escolha o workflow que o gatilho 1 roda."))).toBeTruthy();
  expect(wizard.getByRole("radio", { name: /workflow/i })).toBeTruthy();
  expect(update).not.toHaveBeenCalled();
});
