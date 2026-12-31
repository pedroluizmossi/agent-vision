import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Bot, type Project, type Schedule, type Task, type WorkflowInfo, type WorkflowRunItem } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = "2026-12-01T10:00:00Z";
const later = new Date(Date.now() + 3 * 3600_000).toISOString();

const projects: Project[] = [{ id: "p-api", name: "api", path: "/src/api", created_at: now }];

const bot: Bot = {
  id: "b1",
  name: "Relatório",
  description: "",
  avatar: null,
  preset_id: null,
  instructions: "Resuma o dia.",
  home_project: "p-api",
  triggers: [],
  paused: false,
  link_ids: [],
  links: [],
  created_at: now,
  updated_at: now,
};

const schedule: Schedule = {
  id: "s1",
  name: "Relatório da manhã",
  enabled: true,
  recurrence: { every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] },
  target: { kind: "bot", bot_id: "b1", prompt: "Resuma ontem" },
  catch_up: false,
  skip_if_running: true,
  next_run: later,
  last_run: now,
  last_task: "t1",
  last_status: "completed",
  last_error: null,
  created_at: now,
  updated_at: now,
};

const lastTask = {
  ...taskDefaults,
  id: "t1",
  status: "completed",
  prompt: "Resuma ontem",
  agent: "claude_code",
  cwd: "/src/api",
  created_at: now,
  started_at: now,
  finished_at: now,
} as unknown as Task;

function setupDaemon(schedules: Schedule[] = [schedule]) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "bots").mockResolvedValue([bot]);
  vi.spyOn(api, "task").mockResolvedValue(lastTask);
  vi.spyOn(api, "schedules").mockResolvedValue(schedules);
  vi.spyOn(api, "schedulePreview").mockResolvedValue(["2026-12-07T12:00:00Z", "2026-12-08T12:00:00Z", "2026-12-09T12:00:00Z"]);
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

test("a lista mostra a recorrência por extenso, o alvo, a próxima e a última execução", async () => {
  setupDaemon();
  const update = vi.spyOn(api, "updateSchedule").mockImplementation(async (_id, input) => ({ ...schedule, ...input }) as Schedule);
  const runNow = vi.spyOn(api, "runScheduleNow").mockResolvedValue(lastTask);
  renderApp("/schedules");
  const row = within(await screen.findByRole("listitem", { name: "Relatório da manhã" }));
  expect(row.getByText("Dias úteis às 09:00")).toBeTruthy();
  expect(await row.findByRole("link", { name: "Relatório" })).toBeTruthy();
  expect(row.getByText("· Resuma ontem")).toBeTruthy();
  expect(row.getByText(/^em [23] h/)).toBeTruthy();
  expect(await row.findByText("Concluída")).toBeTruthy();
  // O estado vem do próprio agendamento (`last_status`), sem consultar a tarefa.
  expect(row.getByRole("link", { name: "Abrir a última execução" }).getAttribute("href")).toBe("/tasks/t1");
  expect(api.task).not.toHaveBeenCalled();

  fireEvent.click(row.getByRole("button", { name: "Rodar agora" }));
  await waitFor(() => expect(runNow).toHaveBeenCalledWith("s1"));

  const toggled = await agent.act({ steps: [{ ref: "Ligar Relatório da manhã", action: "toggle" }] });
  expect(toggled.ok, toggled.error?.message).toBe(true);
  await waitFor(() => expect(update).toHaveBeenCalledWith("s1", expect.objectContaining({ enabled: false, name: "Relatório da manhã" })));
});

test("novo agendamento pela paleta: a frase e as próximas execuções aparecem enquanto edita", async () => {
  setupDaemon([]);
  const create = vi.spyOn(api, "createSchedule").mockImplementation(async (input) => ({ ...schedule, ...input, id: "s2" }) as Schedule);
  renderApp("/schedules");
  expect(await screen.findByText(/Nenhum agendamento ainda/)).toBeTruthy();
  expect(runAction("schedules.new")).toBe(true);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));

  // Começa diário nos dias úteis; a prévia vem do daemon.
  expect(dialog.getByText("Dias úteis às 09:00")).toBeTruthy();
  const preview = within(await dialog.findByRole("list", { name: "Próximas execuções" }));
  expect(preview.getAllByRole("listitem")).toHaveLength(3);
  await waitFor(() => expect(api.schedulePreview).toHaveBeenCalledWith({ every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] }));

  // Só segunda e quarta.
  fireEvent.click(dialog.getByRole("button", { name: "terça" }));
  fireEvent.click(dialog.getByRole("button", { name: "quinta" }));
  fireEvent.click(dialog.getByRole("button", { name: "sexta" }));
  expect(await dialog.findByText("Segunda e quarta às 09:00")).toBeTruthy();
  await waitFor(() => expect(api.schedulePreview).toHaveBeenCalledWith({ every: "daily", time: "09:00", weekdays: [1, 3] }));

  fireEvent.input(dialog.getByRole("textbox", { name: "Nome" }), { target: { value: "Testes da semana" } });
  await waitFor(() => expect(api.projects).toHaveBeenCalled());
  const filled = await agent.act({
    steps: [
      { ref: "Projeto", action: "setValue", args: ["api"] },
      { ref: "O que a tarefa deve fazer", action: "setValue", args: ["Rode os testes lentos"] },
    ],
  });
  expect(filled.ok, filled.error?.message).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar agendamento" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0]![0]).toEqual({
    name: "Testes da semana",
    enabled: true,
    recurrence: { every: "daily", time: "09:00", weekdays: [1, 3] },
    target: { kind: "task", project_id: "p-api", preset_id: null, prompt: "Rode os testes lentos" },
    catch_up: false,
    skip_if_running: true,
  });
});

test("o editor recusa salvar sem nome e sem o pedido da tarefa", async () => {
  setupDaemon([]);
  const create = vi.spyOn(api, "createSchedule");
  renderApp("/schedules");
  fireEvent.click(await screen.findByRole("button", { name: "Novo agendamento" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar agendamento" }));
  expect(await dialog.findByText("Dê ao agendamento um nome de até 60 caracteres.")).toBeTruthy();
  expect(dialog.getByText("Escolha o projeto.")).toBeTruthy();
  expect(dialog.getByText("Escreva o que a tarefa deve fazer.")).toBeTruthy();
  expect(create).not.toHaveBeenCalled();
});

test("na tela do bot, Novo agendamento já vem com o bot como alvo; mensal mostra o dia por extenso", async () => {
  setupDaemon([]);
  vi.spyOn(api, "bot").mockResolvedValue(bot);
  vi.spyOn(api, "botRuns").mockResolvedValue([]);
  vi.spyOn(api, "botEvents").mockResolvedValue([]);
  const create = vi.spyOn(api, "createSchedule").mockImplementation(async (input) => ({ ...schedule, ...input, id: "s3" }) as Schedule);
  renderApp("/bots/b1");
  await screen.findByRole("heading", { name: "Relatório" });
  expect(runAction("schedules.new")).toBe(true);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));
  const monthly = await agent.act({ steps: [{ ref: "Com que frequência", action: "setValue", args: ["monthly"] }] });
  expect(monthly.ok, monthly.error?.message).toBe(true);
  expect(await dialog.findByText("Todo dia 1 do mês às 09:00")).toBeTruthy();
  fireEvent.input(dialog.getByRole("textbox", { name: "Nome" }), { target: { value: "Fechamento" } });
  fireEvent.click(dialog.getByRole("button", { name: "Salvar agendamento" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0]![0]).toMatchObject({
    recurrence: { every: "monthly", day: 1, time: "09:00" },
    target: { kind: "bot", bot_id: "b1", prompt: "" },
  });
});

test("ligar um agendamento recusado pelo daemon mostra o motivo na linha", async () => {
  setupDaemon([{ ...schedule, enabled: false, recurrence: { every: "once", at: "2026-01-01T09:00:00Z" }, next_run: null }]);
  vi.spyOn(api, "updateSchedule").mockRejectedValue(new Error("a data do agendamento já passou"));
  renderApp("/schedules");
  const row = within(await screen.findByRole("listitem", { name: "Relatório da manhã" }));
  const toggled = await agent.act({ steps: [{ ref: "Ligar Relatório da manhã", action: "toggle" }] });
  expect(toggled.ok, toggled.error?.message).toBe(true);
  expect(await row.findByText("a data do agendamento já passou")).toBeTruthy();
});

test("agendamento desligado porque o bot sumiu diz que é preciso escolher outro alvo para religar", async () => {
  setupDaemon([{ ...schedule, enabled: false, next_run: null, target: { kind: "bot", bot_id: "b-apagado", prompt: "" }, last_error: "o bot não existe mais" }]);
  renderApp("/schedules");
  const row = within(await screen.findByRole("listitem", { name: "Relatório da manhã" }));
  expect(row.getByText("o bot não existe mais")).toBeTruthy();
  expect(await row.findByText(/Escolha outro alvo em Editar para ligar de novo/)).toBeTruthy();
  expect(row.getByText("Bot não encontrado")).toBeTruthy();
});

test("o menu da agenda desativa apenas o agendamento escolhido", async () => {
  setupDaemon();
  const update = vi.spyOn(api, "updateSchedule").mockImplementation(async (_id, input) => ({ ...schedule, ...input }) as Schedule);
  renderApp("/schedules");
  fireEvent.contextMenu(await screen.findByText("Relatório da manhã"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Desativar" }));
  await waitFor(() => expect(update).toHaveBeenCalledWith("s1", expect.objectContaining({ enabled: false })));
});

test("agendar um workflow pede as entradas, e a linha mostra a última execução e o histórico", async () => {
  const workflow: WorkflowInfo = {
    name: "semanal", title: "Revisão semanal", steps: 2, permission: "read-only", errors: [],
    inputs: [{ id: "alvo", prompt: "O que revisar", type: "string", required: true, choices: [] }],
  };
  const target = { kind: "workflow" as const, project_id: "p-api", workflow: "semanal", inputs: { alvo: "src" } };
  const saved: Schedule = { ...schedule, id: "s9", name: "Toda segunda", target, last_task: null, last_status: null, last_workflow: "r1", last_workflow_status: "succeeded" };
  setupDaemon([saved]);
  vi.spyOn(api, "workflows").mockResolvedValue([workflow]);
  const runs = vi.spyOn(api, "workflowRuns").mockResolvedValue([{
    id: "r1", workflow: "semanal", title: "Revisão semanal", hash: "h", project: "p-api", inputs: target.inputs, status: "succeeded", started_at: now, finished_at: now, error: null,
    waited_secs: 0, waiting_since: null, resumed_from: null, origin: "schedule", origin_id: "s9", progress: { total: 2, done: 2, failed: 0, running: [] },
  } as WorkflowRunItem]);
  const create = vi.spyOn(api, "createSchedule").mockImplementation(async (input) => ({ ...saved, ...input, id: "s2" }) as Schedule);
  renderApp("/schedules");
  const row = within(await screen.findByRole("listitem", { name: "Toda segunda" }));
  expect(await row.findByRole("link", { name: "Revisão semanal" })).toBeTruthy();
  expect(row.getByRole("link", { name: "Abrir a última execução" }).getAttribute("href")).toContain("run=r1");
  fireEvent.click(row.getByRole("button", { name: /^Histórico/ }));
  expect(within(await row.findByRole("list", { name: /Toda segunda/ })).getByRole("link", { name: "Revisão semanal" })).toBeTruthy();
  expect(runs).toHaveBeenCalledWith({ origin: "s9", limit: 10 });

  expect(runAction("schedules.new")).toBe(true);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo agendamento" }));
  fireEvent.change(dialog.getByRole("textbox", { name: "Nome" }), { target: { value: "Semanal" } });
  fireEvent.click(dialog.getByRole("radio", { name: "Um workflow" }));
  for (const [field, option] of [["Projeto", "api"], ["Workflow", "Revisão semanal"]] as const) {
    fireEvent.click(dialog.getByRole("combobox", { name: field }));
    fireEvent.click(await screen.findByRole("option", { name: option }));
  }
  fireEvent.click(dialog.getByRole("button", { name: "Salvar agendamento" }));
  expect(await dialog.findByText("Preencha o que o workflow pede.")).toBeTruthy();
  expect(create).not.toHaveBeenCalled();
  fireEvent.change(dialog.getByRole("textbox", { name: "O que revisar" }), { target: { value: "src" } });
  fireEvent.click(dialog.getByRole("button", { name: "Salvar agendamento" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ name: "Semanal", target })));
});

test("uma releitura que falha não troca a Agenda e os Bots carregados pelo erro", async () => {
  setupDaemon();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/schedules"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByRole("listitem", { name: "Relatório da manhã" });
  vi.mocked(api.schedules).mockRejectedValue(new Error("fora do ar"));
  await act(() => client.refetchQueries({ queryKey: ["schedules"] }));
  expect(client.getQueryState(["schedules"])?.status).toBe("error");
  expect(screen.getByRole("listitem", { name: "Relatório da manhã" })).toBeTruthy();
  expect(screen.queryByText("fora do ar")).toBeNull();
});

test("editar um agendamento com o daemon fora do ar avisa em vez de não fazer nada", async () => {
  setupDaemon();
  renderApp("/schedules");
  const error = vi.spyOn(toast, "error");
  await screen.findByRole("listitem", { name: "Relatório da manhã" });
  vi.mocked(api.schedules).mockRejectedValue(new Error("fora do ar"));
  act(() => void runAction("schedules.new", { scheduleId: "s1" }));
  await waitFor(() => expect(error).toHaveBeenCalledWith("fora do ar"));
});
