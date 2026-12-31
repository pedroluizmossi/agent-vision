import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Bot, type BotSummary, type Preset, type Project, type Schedule } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const now = "2026-12-01T10:00:00Z";
const projects: Project[] = [{ id: "p-api", name: "api", path: "/src/api", created_at: now }];

const investigator: Preset = {
  id: "inv", name: "Investigador", description: "Explora o código.", agent: "claude_code", model: null, effort: null,
  autonomy: "full", isolated: false, instructions: "", delegates_to: [], plugin_tools: ["code-index", "ai-memory"],
  created_at: now, updated_at: now,
};
const reviewer: Preset = { ...investigator, id: "rev", name: "Revisor", plugin_tools: [] };

const bot: Bot = {
  id: "b1", name: "Relatório diário", description: "Resume o dia.", avatar: null, preset_id: "inv",
  instructions: "Resuma.", home_project: "p-api", triggers: [], paused: false,
  link_ids: [], links: [], created_at: now, updated_at: now,
};
const docs: Bot = { ...bot, id: "b2", name: "Docs", preset_id: null };

/** Hoje às `h` horas, na hora local (a agenda agrupa por dia local). */
const today = (h: number) => {
  const d = new Date();
  d.setHours(h, 0, 0, 0);
  return d.toISOString();
};
const inDays = (days: number, h: number) => {
  const d = new Date();
  d.setDate(d.getDate() + days);
  d.setHours(h, 0, 0, 0);
  return d.toISOString();
};

const schedule: Schedule = {
  id: "s1", name: "Relatório da manhã", enabled: true, recurrence: { every: "daily", time: "09:00", weekdays: [] },
  target: { kind: "bot", bot_id: "b1", prompt: "" }, catch_up: false, skip_if_running: true, next_run: inDays(1, 9),
  last_run: null, last_task: null, last_status: null, last_error: null, created_at: now, updated_at: now,
};
const poll: Schedule = { ...schedule, id: "s2", name: "Vigia", recurrence: { every: "interval", minutes: 60 } };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "presets").mockResolvedValue([investigator, reviewer]);
  vi.spyOn(api, "presetUsage").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "bots").mockResolvedValue([bot, docs]);
  vi.spyOn(api, "bot").mockImplementation(async (id) => (id === "b1" ? bot : docs));
  vi.spyOn(api, "botRuns").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([bot, docs].map((b): BotSummary => ({
    bot: b, running: 0, last_run: null, next_schedule: null, recent: [],
  })));
  vi.spyOn(api, "links").mockResolvedValue([]);
  vi.spyOn(api, "schedules").mockResolvedValue([schedule, poll]);
  vi.spyOn(api, "scheduleRuns").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

function renderApp(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("a navegação tem Bots e Agenda, e os agents saíram do cabeçalho para uma aba dos bots", async () => {
  setup();
  renderApp("/bots");
  const nav = within(await screen.findByRole("navigation", { name: "Navegação principal" }));
  expect(nav.getByRole("link", { name: /Bots/ }).getAttribute("href")).toBe("/bots");
  expect(nav.getByRole("link", { name: /Agenda/ }).getAttribute("href")).toBe("/schedules");
  expect(screen.queryByRole("button", { name: "Presets de agent" })).toBeNull();
  const area = within(await screen.findByRole("navigation", { name: "Área dos bots" }));
  expect(area.getAllByRole("link").map((link) => link.textContent?.trim())).toEqual(["Bots", "Agents", "Vínculos"]);
  // O cartão do bot diz com qual agent ele roda e leva até ele.
  const card = within(await screen.findByRole("listitem", { name: "Relatório diário" }));
  expect(card.getByRole("link", { name: "Investigador" }).getAttribute("href")).toBe("/agents?preset=inv");
  expect(within(screen.getByRole("listitem", { name: "Docs" })).getByText("A CLI padrão do app")).toBeTruthy();
});

test("a tela Agents abre o agent da URL e mostra os bots que o usam, com o atalho para um bot novo", async () => {
  setup();
  renderApp("/agents?preset=inv");
  await screen.findByRole("heading", { level: 1, name: "Agents" });
  expect(await screen.findByRole("form", { name: "Preset Investigador" })).toBeTruthy();
  const bots = within(await screen.findByRole("list", { name: "Bots com este agent" }));
  // Só os bots que executam com o preset.
  const links = bots.getAllByRole("link");
  expect(links.map((link) => link.textContent?.replace(/\s+/g, " ").trim())).toEqual(["Relatório diário"]);
  expect(links[0]!.getAttribute("href")).toBe("/bots/b1");

  fireEvent.click(screen.getByRole("button", { name: "Criar bot com este agent" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Novo bot" }));
  expect(wizard).toBeTruthy();
});

test("no assistente, o passo Agent mostra o agent escolhido e cria um novo sem sair", async () => {
  setup();
  const create = vi.spyOn(api, "createPreset").mockImplementation(async (input) => ({ ...investigator, ...input, id: "novo" }));
  renderApp("/bots/b1");
  fireEvent.click(await screen.findByRole("button", { name: "Editar" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Editar Relatório diário" }));
  fireEvent.click(wizard.getByRole("button", { name: /Agent e missão/ }));
  const card = within(await wizard.findByLabelText("Investigador"));
  expect(card.getByText("Total")).toBeTruthy();
  expect(card.getByText("code-index")).toBeTruthy();

  fireEvent.click(card.getByRole("button", { name: "Novo agent" }));
  const editor = within(await screen.findByRole("dialog", { name: "Agents" }));
  fireEvent.input(await editor.findByRole("textbox", { name: "Nome" }), { target: { value: "Relator" } });
  fireEvent.click(editor.getByRole("button", { name: "Criar preset" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0]![0]).toMatchObject({ name: "Relator" });
});

test("a Agenda mostra os próximos 7 dias, com as horas de cada agendamento", async () => {
  setup();
  vi.spyOn(api, "scheduleAgenda").mockResolvedValue([
    ...Array.from({ length: 6 }, (_, i) => ({ schedule_id: "s2", at: today(17 + i > 23 ? 23 : 17 + i) })),
    { schedule_id: "s1", at: inDays(1, 9) },
  ]);
  renderApp("/schedules");
  await screen.findByRole("heading", { level: 1, name: "Agenda" });
  const week = within(await screen.findByRole("list", { name: "Próximos 7 dias" }));
  const todayBox = within(await week.findByRole("listitem", { name: "Hoje" }));
  // Mais de quatro vezes no dia vira contagem.
  expect(todayBox.getByText("Vigia")).toBeTruthy();
  expect(todayBox.getByText("6 execuções")).toBeTruthy();
  const tomorrow = within(week.getByRole("listitem", { name: "Amanhã" }));
  expect(tomorrow.getByText("Relatório da manhã")).toBeTruthy();
  expect(tomorrow.getByText("09:00")).toBeTruthy();
});

test("a semana da Agenda diz que carrega enquanto as execuções não chegam", async () => {
  setup();
  vi.spyOn(api, "scheduleAgenda").mockReturnValue(new Promise(() => {}));
  renderApp("/schedules");
  const week = within((await screen.findByRole("heading", { name: "Próximos 7 dias" })).closest("section")!);
  expect(week.getByRole("status").textContent).toBe("Carregando…");
});

test("o bot criado a partir de um agent continua com ele depois de escolher o modelo", async () => {
  setup();
  const create = vi.spyOn(api, "createBot").mockImplementation(async (input) => ({ ...bot, ...input, id: "b9" }) as Bot);
  renderApp("/agents?preset=inv");
  fireEvent.click(await screen.findByRole("button", { name: "Criar bot com este agent" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Novo bot" }));
  fireEvent.click(await wizard.findByRole("button", { name: /^Investigador de falhas/ }));
  fireEvent.click(await wizard.findByRole("button", { name: "Continuar" }));
  expect(await wizard.findByLabelText("Investigador")).toBeTruthy();
  for (let i = 0; i < 3; i++) fireEvent.click(await wizard.findByRole("button", { name: "Continuar" }));
  fireEvent.click(await wizard.findByRole("button", { name: "Criar bot" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ preset_id: "inv" })));
});

test("a falha ao ler os vínculos aparece no assistente, em vez de dizer que não há nenhum", async () => {
  setup();
  vi.spyOn(api, "links").mockRejectedValue(new Error("fora do ar"));
  renderApp("/bots/b1");
  fireEvent.click(await screen.findByRole("button", { name: "Editar" }));
  const wizard = within(await screen.findByRole("dialog", { name: "Editar Relatório diário" }));
  fireEvent.click(wizard.getByRole("button", { name: /Vínculos/ }));
  expect((await wizard.findByRole("alert")).textContent).toBe("fora do ar");
});
