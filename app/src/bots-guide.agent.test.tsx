import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Bot, type BotSummary, type Preset, type Project, type RecentRun, type Schedule, type Task } from "@/api";
import { AGENDA_GUIDE_KEY, BOTS_GUIDE_KEY } from "@/components/bots/BotsGuide";
import { BOT_TEMPLATES } from "@/lib/bots";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = "2026-12-01T10:00:00Z";
const later = new Date(Date.now() + 20 * 60_000).toISOString();
const muchLater = new Date(Date.now() + 5 * 3600_000).toISOString();

const projects: Project[] = [{ id: "p-api", name: "api", path: "/src/api", created_at: now }];

const bot: Bot = {
  id: "b1",
  name: "Revisor",
  kind: "general",
  description: "Revisa todo PR novo.",
  avatar: null,
  preset_id: null,
  instructions: "Você revisa PRs.",
  home_project: "p-api",
  triggers: [
    { id: "t1", event: "pull_opened", enabled: true, action: "run", prompt: "Revise {{pull.url}}" },
    { id: "t2", event: "pull_merged", enabled: false, action: "run", prompt: "" },
  ],
  analyst_preset_id: null,
  editor_preset_id: null,
  paused: false,
  link_ids: [],
  links: [],
  created_at: now,
  updated_at: now,
};

const quiet: Bot = { ...bot, id: "b2", name: "Calado", description: "", triggers: [] };

const task = (id: string, status: string, title: string, started: string): Task =>
  ({
    ...taskDefaults,
    id,
    status,
    prompt: title,
    title,
    agent: "claude_code",
    cwd: "/src/api",
    created_at: started,
    started_at: started,
    finished_at: null,
    meta: { "bot.id": "b1", "bot.source": "schedule", "schedule.id": "s1" },
    cost_usd: 0.42,
  }) as unknown as Task;

// O daemon devolve as mais novas primeiro.
const runs = [
  task("r3", "running", "Revisor: PR 44", "2026-12-01T09:00:00Z"),
  task("r2", "failed", "Revisor: PR 43", "2026-12-01T08:00:00Z"),
  task("r1", "completed", "Revisor: PR 42", "2026-12-01T07:00:00Z"),
];

/** O que o resumo dos bots traz das execuções (`BotSummary.recent`), das mais novas às mais antigas. */
const recent: RecentRun[] = runs.map((r) => ({
  id: r.id, title: r.title ?? "", status: r.status, created_at: r.created_at,
  cost_usd: r.cost_usd, api_equivalent_usd: r.api_equivalent_usd ?? null, cost_estimated: r.cost_estimated ?? false,
}));

const schedule = (over: Partial<Schedule> & Pick<Schedule, "id" | "name" | "target">): Schedule => ({
  enabled: true,
  recurrence: { every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] },
  catch_up: false,
  skip_if_running: true,
  next_run: muchLater,
  last_run: null,
  last_task: null,
  last_status: null,
  last_error: null,
  created_at: now,
  updated_at: now,
  ...over,
});

const schedules: Schedule[] = [
  schedule({ id: "s1", name: "Revisão da manhã", target: { kind: "bot", bot_id: "b1", prompt: "" }, next_run: later }),
  schedule({ id: "s2", name: "Testes lentos", target: { kind: "task", project_id: "p-api", preset_id: null, prompt: "Rode os testes" } }),
  schedule({ id: "s3", name: "Desligado", enabled: false, target: { kind: "bot", bot_id: "b1", prompt: "" } }),
];

function setupDaemon({ bots = [bot, quiet], list = schedules }: { bots?: Bot[]; list?: Schedule[] } = {}) {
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
  vi.spyOn(api, "botSummaries").mockResolvedValue(bots.map((b): BotSummary => ({
    bot: b, running: b.id === "b1" ? 1 : 0, pending: 0, last_run: b.id === "b1" ? now : null, next_schedule: null,
    recent: b.id === "b1" ? recent : [],
  })));
  vi.spyOn(api, "botRuns").mockResolvedValue(runs);
  vi.spyOn(api, "links").mockResolvedValue([]);
  vi.spyOn(api, "schedules").mockResolvedValue(list);
  vi.spyOn(api, "scheduleRuns").mockResolvedValue([runs[2]!]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

function renderApp(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  const view = render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, view };
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("sem bots, Como funciona abre com os cinco passos; recolhido, continua recolhido na volta", async () => {
  setupDaemon({ bots: [], list: [] });
  const { view } = renderApp("/bots");
  const steps = within(await screen.findByRole("list", { name: "Como um bot funciona" }));
  expect(steps.getAllByRole("listitem")).toHaveLength(5);
  expect(steps.getByRole("link", { name: "Agents" }).getAttribute("href")).toBe("/agents");
  expect(steps.getByRole("link", { name: "Vínculos" }).getAttribute("href")).toBe("/links");
  expect(steps.getByRole("link", { name: "Agenda" }).getAttribute("href")).toBe("/schedules");
  expect(steps.getByRole("link", { name: "Tarefas dos bots" }).getAttribute("href")).toBe("/tasks?bot=any");

  fireEvent.click(steps.getByRole("button", { name: "Novo bot" }));
  expect(await screen.findByRole("dialog", { name: "Novo bot" })).toBeTruthy();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo bot" })).toBeNull());

  const collapsed = await agent.act({ steps: [{ ref: "Como funciona", action: "click" }] });
  expect(collapsed.ok, collapsed.error?.message).toBe(true);
  await waitFor(() => expect(screen.queryByRole("list", { name: "Como um bot funciona" })).toBeNull());
  expect(localStorage.getItem(BOTS_GUIDE_KEY)).toBe("false");

  view.unmount();
  renderApp("/bots");
  const trigger = await screen.findByRole("button", { name: /Como funciona/ });
  expect(trigger.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("list", { name: "Como um bot funciona" })).toBeNull();
});

test("com bots, Como funciona começa recolhido e abrir é lembrado; a Agenda tem a ajuda dela", async () => {
  setupDaemon();
  const { view } = renderApp("/bots");
  await screen.findByRole("listitem", { name: "Revisor" });
  const trigger = screen.getByRole("button", { name: /Como funciona/ });
  expect(trigger.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(trigger);
  expect(await screen.findByRole("list", { name: "Como um bot funciona" })).toBeTruthy();
  expect(localStorage.getItem(BOTS_GUIDE_KEY)).toBe("true");

  view.unmount();
  renderApp("/schedules");
  // A Agenda não é mais aba dos bots: a ajuda dela é outra, com a escolha guardada à parte (com agendamentos,
  // começa recolhida).
  await screen.findByRole("heading", { level: 1, name: "Agenda" });
  expect(screen.queryByRole("list", { name: "Como um bot funciona" })).toBeNull();
  const agendaTrigger = await screen.findByRole("button", { name: /Como funciona a agenda/ });
  expect(agendaTrigger.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(agendaTrigger);
  const agenda = within(await screen.findByRole("list", { name: "Como um agendamento funciona" }));
  expect(agenda.getAllByRole("listitem")).toHaveLength(3);
  expect(localStorage.getItem(AGENDA_GUIDE_KEY)).toBe("true");
});

test("o cartão do bot mostra os gatilhos ligados e as últimas execuções como bolinhas, da mais antiga à mais nova", async () => {
  setupDaemon();
  renderApp("/bots");
  const card = within(await screen.findByRole("listitem", { name: "Revisor" }));
  const chips = within(card.getByRole("list", { name: "Quando Revisor age" }));
  // Só o que está ligado: o PR aberto e o agendamento ligado do bot.
  expect(chips.getAllByRole("listitem").map((li) => li.textContent?.trim())).toEqual(["PR aberto", "Dias úteis às 09:00"]);

  const strip = within(await card.findByRole("list", { name: "Últimas execuções de Revisor" }));
  const dots = strip.getAllByRole("link");
  expect(dots.map((a) => a.getAttribute("aria-label")?.split(" — ")[0])).toEqual(["Revisor: PR 42", "Revisor: PR 43", "Revisor: PR 44"]);
  expect(dots[2]!.getAttribute("aria-label")).toMatch(/^Revisor: PR 44 — Rodando, /);
  expect(dots[1]!.getAttribute("aria-label")).toMatch(/— Falhou, /);
  expect(dots[0]!.getAttribute("href")).toBe("/tasks/r1");
  // As execuções vêm do resumo: o cartão não consulta as execuções de cada bot.
  expect(api.botRuns).not.toHaveBeenCalled();

  // O bot que nunca rodou diz que só age quando pedem e não mostra a faixa.
  const other = within(screen.getByRole("listitem", { name: "Calado" }));
  expect(other.getByText("Só quando você pede")).toBeTruthy();
  expect(other.queryByRole("list", { name: "Últimas execuções de Calado" })).toBeNull();
});

test("agendamentos: o resumo no alto, os grupos Bots e Tarefas e o histórico recolhível de cada um", async () => {
  setupDaemon();
  renderApp("/schedules");
  expect(await screen.findByText("2 ligados")).toBeTruthy();
  expect(screen.getByText(/^próxima: Revisão da manhã, em 20 min/)).toBeTruthy();

  const bots = within(screen.getByRole("list", { name: "Bots" }));
  expect(bots.getAllByRole("listitem").map((li) => li.getAttribute("aria-label"))).toEqual(["Revisão da manhã", "Desligado"]);
  const tasks = within(screen.getByRole("list", { name: "Tarefas" }));
  expect(tasks.getAllByRole("listitem").map((li) => li.getAttribute("aria-label"))).toEqual(["Testes lentos"]);

  expect(api.scheduleRuns).not.toHaveBeenCalled();
  const opened = await agent.act({ steps: [{ ref: "Histórico de Revisão da manhã", action: "click" }] });
  expect(opened.ok, opened.error?.message).toBe(true);
  const history = within(await screen.findByRole("list", { name: "Execuções de Revisão da manhã" }));
  expect(history.getByRole("link", { name: "Revisor: PR 42" }).getAttribute("href")).toBe("/tasks/r1");
  expect(history.getByText("Concluída")).toBeTruthy();
  expect(history.getByText(/0,42/)).toBeTruthy();
  expect(api.scheduleRuns).toHaveBeenCalledWith("s1", 10);
});

test("todo modelo do seletor mostra título e texto, nunca a chave do texto", async () => {
  setupDaemon({ bots: [], list: [] });
  renderApp("/bots");
  const section = within(await screen.findByRole("region", { name: "Ponto de partida" }));
  const buttons = section.getAllByRole("button");
  expect(buttons).toHaveLength(BOT_TEMPLATES.length);
  for (const button of buttons) {
    expect(button.textContent ?? "").not.toMatch(/bots\.templates\./);
    expect(button.textContent?.trim()).not.toBe("");
  }
  expect(section.getByRole("button", { name: /^Investigador de falhas/ })).toBeTruthy();
  expect(section.getByRole("button", { name: /^Triagem de itens/ })).toBeTruthy();
});

test("agendamento de tarefa com preset apagado avisa que o preset sumiu e que roda com o agent padrão", async () => {
  setupDaemon({ list: [schedule({ id: "s9", name: "Com preset", target: { kind: "task", project_id: "p-api", preset_id: "sumiu", prompt: "x" } })] });
  renderApp("/schedules");
  const row = within(await screen.findByRole("listitem", { name: "Com preset" }));
  const warning = await row.findByText("preset removido: usa o agent padrão");
  expect(warning.className).toContain("text-cancelled");
});

test("cartão com os gatilhos todos desligados diz isso, e um resumo sem `recent` (daemon antigo) não quebra a lista", async () => {
  const off: Bot = { ...bot, id: "b3", name: "Parado", triggers: [{ id: "t9", event: "pull_opened", enabled: false, action: "run", prompt: "" }] };
  setupDaemon({ bots: [off], list: [] });
  vi.spyOn(api, "botSummaries").mockResolvedValue([
    { bot: off, running: 0, pending: 0, last_run: null, next_schedule: null } as unknown as BotSummary,
  ]);
  renderApp("/bots");
  const card = within(await screen.findByRole("listitem", { name: "Parado" }));
  expect(card.getByText("Gatilhos desligados")).toBeTruthy();
  expect(card.queryByText("Só quando você pede")).toBeNull();
  expect(card.queryByRole("list", { name: "Últimas execuções de Parado" })).toBeNull();
});

test("visão geral com gatilho desligado: Editar gatilhos abre o assistente em Gatilhos, com Ligado e Desligado escritos", async () => {
  setupDaemon();
  vi.spyOn(api, "bot").mockResolvedValue(bot);
  vi.spyOn(api, "botRequests").mockResolvedValue([]);
  vi.spyOn(api, "botEvents").mockResolvedValue([]);
  renderApp("/bots/b1");
  fireEvent.click(await screen.findByRole("button", { name: "Editar gatilhos" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Editar Revisor" }));
  expect(wizard.getByRole("button", { current: "step" }).textContent).toMatch(/Gatilhos/);
  expect(within(wizard.getByRole("listitem", { name: "Gatilho 1" })).getByText("Ligado")).toBeTruthy();
  expect(within(wizard.getByRole("listitem", { name: "Gatilho 2" })).getByText("Desligado")).toBeTruthy();
});

test("fechar o assistente vazio fecha direto; com algo preenchido, pergunta antes de descartar", async () => {
  setupDaemon();
  renderApp("/bots");
  await screen.findByRole("listitem", { name: "Revisor" });
  const openWizard = async () => {
    fireEvent.click(screen.getAllByRole("button", { name: "Novo bot" })[0]!);
    return within(await screen.findByRole("dialog", { name: "Novo bot" }));
  };

  let wizard = await openWizard();
  fireEvent.click(wizard.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo bot" })).toBeNull());
  expect(screen.queryByRole("alertdialog", { name: "Descartar o bot?" })).toBeNull();

  wizard = await openWizard();
  fireEvent.click(wizard.getByRole("button", { name: /^Revisor de PR/ }));
  await wizard.findByRole("textbox", { name: "Nome" });
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  let confirm = within(await screen.findByRole("alertdialog", { name: "Descartar o bot?" }));
  fireEvent.click(confirm.getByRole("button", { name: "Continuar editando" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog", { name: "Descartar o bot?" })).toBeNull());
  expect(screen.getByRole("dialog", { name: "Novo bot" })).toBeTruthy();

  fireEvent.click(wizard.getByRole("button", { name: "Cancelar" }));
  confirm = within(await screen.findByRole("alertdialog", { name: "Descartar o bot?" }));
  fireEvent.click(confirm.getByRole("button", { name: "Descartar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo bot" })).toBeNull());
});

test("preset só leitura no bot avisa que ele não roda comandos", async () => {
  setupDaemon();
  const readOnly = { id: "p-ro", name: "Investigador", autonomy: "read_only", agent: "claude_code", avatar: null } as unknown as Preset;
  vi.spyOn(api, "presets").mockResolvedValue([readOnly]);
  vi.spyOn(api, "bot").mockResolvedValue({ ...bot, preset_id: "p-ro" });
  vi.spyOn(api, "botRequests").mockResolvedValue([]);
  vi.spyOn(api, "botEvents").mockResolvedValue([]);
  renderApp("/bots/b1");
  fireEvent.click(await screen.findByRole("button", { name: "Editar gatilhos" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Editar Revisor" }));
  fireEvent.click(wizard.getByRole("button", { name: /Agent e missão/ }));
  expect(await wizard.findByText(/Este preset é só leitura: o bot lê arquivos, mas não roda comandos/)).toBeTruthy();
});
