import { useActionHandler } from "@/lib/actions";
import { fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Bot, type BotSummary, type Project, type Schedule, type Task } from "@/api";
import { readHomeLayout } from "@/lib/layout";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const created = "2026-12-01T10:00:00Z";
const inMinutes = (minutes: number) => new Date(Date.now() + minutes * 60_000).toISOString();
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

const projects: Project[] = [{ id: "p-api", name: "api", path: "/src/api", created_at: created }];

const bot: Bot = {
  id: "b1",
  name: "Revisor",
  kind: "general",
  description: "Revisa todo PR novo.",
  avatar: { kind: "icon", icon: "bot", color: "teal" },
  preset_id: null,
  instructions: "Você revisa PRs.",
  home_project: "p-api",
  triggers: [],
  analyst_preset_id: null,
  editor_preset_id: null,
  paused: false,
  link_ids: [],
  links: [],
  created_at: created,
  updated_at: created,
};

const schedule = (over: Partial<Schedule> & Pick<Schedule, "id" | "name" | "target">): Schedule => ({
  enabled: true,
  recurrence: { every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] },
  catch_up: false,
  skip_if_running: true,
  next_run: inMinutes(600),
  last_run: null,
  last_task: null,
  last_status: null,
  last_error: null,
  created_at: created,
  updated_at: created,
  ...over,
});

const toBot = { kind: "bot", bot_id: "b1", prompt: "" } as const;
const toProject = { kind: "task", project_id: "p-api", preset_id: null, prompt: "Rode os testes" } as const;

// Fora de ordem de propósito: o bloco ordena pela próxima execução e mostra só três.
const schedules: Schedule[] = [
  schedule({ id: "s1", name: "Relatório semanal", target: toBot, next_run: inMinutes(3 * 24 * 60) }),
  schedule({ id: "s2", name: "Revisão da manhã", target: toBot, next_run: inMinutes(20) }),
  schedule({ id: "s3", name: "Desligado", enabled: false, target: toBot, next_run: inMinutes(5) }),
  schedule({ id: "s4", name: "Testes lentos", target: toProject, recurrence: { every: "interval", minutes: 120 }, next_run: inMinutes(90) }),
  schedule({ id: "s5", name: "Limpeza", target: toProject, next_run: inMinutes(5 * 60) }),
];

const task = (id: string, over: Partial<Task>): Task => ({
  ...taskDefaults,
  id,
  agent: "claude_code",
  cwd: "/src/api",
  status: "completed",
  created_at: ago(120),
  started_at: ago(120),
  finished_at: null,
  ...over,
}) as Task;

const tasks: Task[] = [
  task("r2", { prompt: "revise o PR 44", title: "Revisar PR 44", status: "running", created_at: ago(3), started_at: ago(3), meta: { "bot.id": "b1", "bot.name": "Revisor", "bot.source": "manual" } }),
  task("t9", { prompt: "tarefa comum", title: "Tarefa comum", status: "completed", finished_at: ago(10) }),
  task("r1", { prompt: "revise o PR 43", title: "Revisar PR 43", status: "failed", finished_at: ago(30), meta: { "bot.id": "b1", "bot.name": "Revisor", "bot.source": "pull_opened" } }),
];

function setupDaemon({ bots = [bot], list = schedules, all = tasks }: { bots?: Bot[]; list?: Schedule[]; all?: Task[] } = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue(all);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "githubStatus").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "bots").mockResolvedValue(bots);
  vi.spyOn(api, "botSummaries").mockResolvedValue(bots.map((b): BotSummary => ({
    bot: b, running: 1, pending: 0, last_run: created, next_schedule: null, recent: [],
  })));
  vi.spyOn(api, "schedules").mockResolvedValue(list);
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

function commands() {
  const seen: string[] = [];
  const hook = renderHook(() => {
    useActionHandler("bots.run", () => { seen.push("bots.run"); });
    useActionHandler("schedules.new", () => { seen.push("schedules.new"); });
    useActionHandler("bots.new", () => { seen.push("bots.new"); });
  });
  return { seen, stop: hook.unmount };
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("o bloco Bots e agendamentos mostra os três próximos agendamentos em ordem, com o alvo e quanto falta", async () => {
  setupDaemon();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  const block = within(await screen.findByRole("region", { name: "Bots e agendamentos" }));
  const upcoming = within(await block.findByRole("list", { name: "Próximos agendamentos" }));
  const rows = upcoming.getAllByRole("listitem");
  expect(rows.map((row) => row.getAttribute("aria-label"))).toEqual(["Revisão da manhã", "Testes lentos", "Limpeza"]);

  const first = within(rows[0]!);
  expect(await first.findByText("Dias úteis às 09:00 · Revisor")).toBeTruthy();
  expect(first.getByText(/20 min/)).toBeTruthy();
  expect(rows[0]!.querySelector("[data-av-avatar]")).toBeTruthy();
  expect(first.getByRole("link", { name: "Revisão da manhã" }).getAttribute("href")).toBe("/schedules");
  expect(within(rows[1]!).getByText("A cada 2 horas · api")).toBeTruthy();
});

test("a execução de bot rodando aparece com o avatar do bot, o estado ao vivo e o link da tarefa", async () => {
  setupDaemon();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  const block = within(await screen.findByRole("region", { name: "Bots e agendamentos" }));
  expect(await block.findByText("1 rodando")).toBeTruthy();
  const runs = within(await block.findByRole("list", { name: "Execuções de bots" }));
  // A que roda vem antes da que terminou; a tarefa comum fica de fora.
  expect(runs.getAllByRole("listitem").map((row) => row.getAttribute("aria-label"))).toEqual(["Revisar PR 44", "Revisar PR 43"]);
  const running = runs.getByRole("listitem", { name: "Revisar PR 44" });
  expect(running.querySelector("[data-av-avatar]")).toBeTruthy();
  expect(within(running).getByText("Revisor")).toBeTruthy();
  expect(within(running).getByText("Rodando")).toBeTruthy();
  expect(within(running).getByRole("link", { name: "Revisar PR 44" }).getAttribute("href")).toBe("/tasks/r2");
  expect(within(runs.getByRole("listitem", { name: "Revisar PR 43" })).getByText("Falhou")).toBeTruthy();
});

test("os atalhos pedem a um bot e abrem um novo agendamento", async () => {
  setupDaemon();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  const block = within(await screen.findByRole("region", { name: "Bots e agendamentos" }));
  const { seen, stop } = commands();
  fireEvent.click(await block.findByRole("button", { name: "Pedir a um bot…" }));
  fireEvent.click(block.getByRole("button", { name: "Novo agendamento" }));
  stop();
  expect(seen).toEqual(["bots.run", "schedules.new"]);
});

test("sem bots nem agendamentos, o bloco explica em uma frase e leva a Novo bot", async () => {
  setupDaemon({ bots: [], list: [], all: [] });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  const block = within(await screen.findByRole("region", { name: "Bots e agendamentos" }));
  expect(await block.findByText(/Nenhum bot ou agendamento ainda/)).toBeTruthy();
  expect(block.queryByRole("button", { name: "Pedir a um bot…" })).toBeNull();
  expect(block.queryByRole("list", { name: "Próximos agendamentos" })).toBeNull();
  const { seen, stop } = commands();
  fireEvent.click(block.getByRole("button", { name: "Novo bot" }));
  stop();
  expect(seen).toEqual(["bots.new"]);
});

test("enquanto o resumo dos bots carrega, o bloco espera: nem 'nenhum bot' nem 'Bot removido'", async () => {
  setupDaemon({ list: [] });
  let resolve: (value: BotSummary[]) => void = () => undefined;
  vi.spyOn(api, "botSummaries").mockReturnValue(new Promise((done) => { resolve = done; }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  const block = within(await screen.findByRole("region", { name: "Bots e agendamentos" }));
  await waitFor(() => expect(api.schedules).toHaveBeenCalled());
  expect(await block.findByText("Carregando bots…")).toBeTruthy();
  expect(block.queryByText(/Nenhum bot ou agendamento ainda/)).toBeNull();
  resolve([{ bot, running: 0, pending: 0, last_run: null, next_schedule: null, recent: [] }]);
  expect(await block.findByRole("button", { name: "Pedir a um bot…" })).toBeTruthy();
  expect(block.queryByText(/Nenhum bot ou agendamento ainda/)).toBeNull();
});

test("se o resumo dos bots falha, o bloco avisa em vez de dar os agendamentos de bot como removidos", async () => {
  setupDaemon();
  vi.spyOn(api, "botSummaries").mockRejectedValue(new Error("falhou"));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  const block = within(await screen.findByRole("region", { name: "Bots e agendamentos" }));
  expect(await block.findByText("Não foi possível ler os bots e os agendamentos.")).toBeTruthy();
  expect(block.queryByText(/Bot removido/)).toBeNull();
});

test("Personalizar esconde o bloco Bots e agendamentos", async () => {
  setupDaemon();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Bots e agendamentos" }));
  await screen.findByRole("region", { name: "Bots e agendamentos" });
  fireEvent.click(screen.getByRole("button", { name: "Personalizar" }));
  const editor = within(await screen.findByRole("group", { name: "Layout da visão geral" }));
  expect(within(editor.getByRole("list", { name: "Coluna lateral" })).getByText("Bots e agendamentos")).toBeTruthy();
  fireEvent.click(editor.getByRole("button", { name: "Mostrar Bots e agendamentos" }));
  expect(readHomeLayout(JSON.parse(localStorage.getItem("av.layout.home") ?? "null")).hidden).toEqual(["bots"]);
  fireEvent.click(screen.getByRole("button", { name: "Concluir" }));
  await screen.findByRole("region", { name: "Agora" });
  expect(screen.queryByRole("region", { name: "Bots e agendamentos" })).toBeNull();
});

test("a janela Atividade lista os três próximos agendamentos", async () => {
  setupDaemon();
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "journal").mockResolvedValue([]);
  renderApp();
  fireEvent.click((await screen.findAllByRole("button", { name: /^Atividade/ }))[0]!);
  fireEvent.click(await screen.findByRole("button", { name: "Ver atividade completa" }));
  const panel = within(await screen.findByRole("region", { name: "Atividade" }));
  const section = within(await panel.findByRole("region", { name: /^Próximos agendamentos/ }));
  await waitFor(() =>
    expect(section.getAllByRole("listitem").map((row) => row.getAttribute("aria-label"))).toEqual(["Revisão da manhã", "Testes lentos", "Limpeza"]),
  );
  expect(section.getByText(/20 min/)).toBeTruthy();
});

test("o grupo Próximos agendamentos conta todos os ligados, mesmo mostrando três", async () => {
  setupDaemon();
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "journal").mockResolvedValue([]);
  renderApp();
  fireEvent.click((await screen.findAllByRole("button", { name: /^Atividade/ }))[0]!);
  fireEvent.click(await screen.findByRole("button", { name: "Ver atividade completa" }));
  const panel = within(await screen.findByRole("region", { name: "Atividade" }));
  // Quatro ligados com próxima data (o desligado fica de fora); a lista mostra os três primeiros.
  const section = within(await panel.findByRole("region", { name: "Próximos agendamentos 4" }));
  await waitFor(() => expect(section.getAllByRole("listitem")).toHaveLength(3));
});
