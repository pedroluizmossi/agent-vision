import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { api, type Bot, type PlannedWorkItem, type Schedule, type Task, type WorkItem } from "@/api";
import { indexWork } from "@/lib/planned-work";
import { resolveTargetMenu } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

const failed: Task = { ...taskDefaults,
  id: "11111111-0000-0000-0000-000000000001",
  agent: "codex",
  prompt: "migre o banco",
  cwd: "/home/dev/app",
  status: "failed",
  created_at: "2026-11-24T08:00:00Z",
  role: null,
  model: null,
  autonomy: "read_only",
  started_at: "2026-11-24T08:00:00Z",
  finished_at: "2026-11-24T08:10:00Z",
  exit_code: 1,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};
const running: Task = { ...failed, id: "22222222-0000-0000-0000-000000000002", prompt: "rode os testes", status: "running", finished_at: null };

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([failed]);
  vi.spyOn(api, "tasks").mockResolvedValue([failed]);
  vi.spyOn(api, "task").mockResolvedValue(failed);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
}

test("as ações de uma tarefa saem do catálogo pelo estado dela", async () => {
  renderApp();
  await screen.findByRole("region", { name: "Agora" });
  const ids = (task: Task) => resolveTargetMenu({ kind: "task", task }).map((item) => item.id);
  expect(ids(failed)).toEqual(expect.arrayContaining(["task.retry", "task.delete", "task.pin", "task.toggleClosed"]));
  expect(ids(failed)).not.toContain("task.cancel");
  expect(ids(running)).toContain("task.cancel");
  expect(ids(running)).not.toContain("task.retry");
  // Encerrada pelo usuário, só reabre: reenviar sai da lista.
  expect(ids({ ...failed, closed_at: "2026-11-24T09:00:00Z" })).not.toContain("task.retry");
  // O resumo do painel inicial não traz o que fixar e encerrar precisam.
  expect(resolveTargetMenu({ kind: "task", task: failed, summary: true }).map((item) => item.id)).not.toContain("task.pin");
});

test("reenviar pelo botão e pelo menu de contexto é a mesma ação, desligada nos dois enquanto roda", async () => {
  const success = vi.spyOn(toast, "success");
  let finish!: (task: Task) => void;
  const retry = vi.spyOn(api, "retry").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  renderApp();
  const attention = within(await screen.findByRole("region", { name: "Agora" }));
  const button = await attention.findByRole("button", { name: "Reenviar migre o banco" });
  expect(button.getAttribute("data-action-id")).toBe("task.retry");

  fireEvent.click(button);
  await waitFor(() => expect(retry).toHaveBeenCalledWith(failed.id));
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(true));

  fireEvent.contextMenu(attention.getByRole("link", { name: /migre o banco/ }));
  const item = await screen.findByRole("menuitem", { name: "Reenviar como nova" });
  expect(item.getAttribute("data-action-id")).toBe("task.retry");
  expect(item.getAttribute("aria-disabled") ?? String((item as HTMLButtonElement).disabled)).toBe("true");

  finish({ ...failed, id: "33333333-0000-0000-0000-000000000003", status: "queued" });
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  expect(success).toHaveBeenCalledWith("Reenviada como nova tarefa");
});

test("projetos e sessões também listam as ações pelo alvo de dado", async () => {
  renderApp();
  await screen.findByRole("region", { name: "Agora" });
  const ids = (target: Parameters<typeof resolveTargetMenu>[0]) => resolveTargetMenu(target).map((item) => item.id);
  const project = { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" };
  expect(ids({ kind: "project", project, cwd: project.path })).toEqual(expect.arrayContaining(["project.pause", "project.remove", "project.openTerminal"]));
  expect(ids({ kind: "project", project, cwd: project.path })).not.toContain("project.add");
  expect(ids({ kind: "project", project, cwd: project.path })).not.toContain("project.hide");
  // Pasta fora dos projetos: só copiar o caminho e cadastrar.
  expect(ids({ kind: "project", cwd: "/tmp/solta" })).toEqual(["project.copyPath", "project.add", "project.hide"]);
  // Sem a sessão carregada, só abrir e copiar o id.
  expect(ids({ kind: "session", session: { agent: "codex", id: "s1" } })).toEqual(["session.open", "session.copyId"]);
});

test("agendamentos e bots listam as ações pelo alvo, com o nome no estado", async () => {
  renderApp();
  await screen.findByRole("region", { name: "Agora" });
  const menu = (target: Parameters<typeof resolveTargetMenu>[0]) => resolveTargetMenu(target).map((item) => [item.id, item.title]);
  const schedule = { id: "s1", name: "Diário", enabled: true } as Schedule;
  expect(menu({ kind: "schedule", schedule })).toEqual([
    ["schedule.runNow", "schedules.row.runNow"], ["schedule.edit", "schedules.action.edit"],
    ["schedule.toggle", "contextMenu.disable"], ["schedule.delete", "schedules.action.delete"],
  ]);
  expect(menu({ kind: "schedule", schedule: { ...schedule, enabled: false } })).toContainEqual(["schedule.toggle", "contextMenu.enable"]);
  const bot = { id: "b1", name: "Revisor", paused: true } as Bot;
  expect(menu({ kind: "bot", id: bot.id, bot })).toContainEqual(["bot.togglePause", "bots.action.resume"]);
  // Só com o id, pausar e apagar ficam de fora: precisam do bot carregado.
  expect(menu({ kind: "bot", id: bot.id }).map(([id]) => id)).not.toContain("bot.delete");
});

test("o item planejado segue o estado e o índice de quem chama; o work item de fora é outro alvo", async () => {
  renderApp();
  await screen.findByRole("region", { name: "Agora" });
  const work = (over: Partial<PlannedWorkItem> & Pick<PlannedWorkItem, "id" | "kind">): PlannedWorkItem => ({
    project_id: "p1", title: over.id, description: "", parent_id: null, criteria: [], dependencies: [],
    review_required: false, integration_required: false, status: "open", execution_id: null, note: null,
    evidence: [], accepted_at: null, revision: 1, ...over,
  });
  const feature = work({ id: "f", kind: "feature", status: "in_review", execution_id: "run" });
  const child = work({ id: "c", kind: "task", parent_id: "f", status: "in_progress" });
  const index = indexWork({ items: [feature, child], executions: [], links: [] });
  const menu = resolveTargetMenu({ kind: "planned", item: feature, index });
  // O filho ainda não foi aceito: aceitar aparece, desligado; quebrar some porque já há filhos.
  expect(menu.find((item) => item.id === "planned.accept")?.disabled).toBe(true);
  expect(menu.map((item) => item.id)).not.toContain("planned.split");
  // Sugerir critérios só no item que ainda não tem nenhum.
  const ids = (item: PlannedWorkItem) => resolveTargetMenu({ kind: "planned", item, index }).map((entry) => entry.id);
  expect(ids(child)).toContain("planned.criteria");
  expect(ids({ ...child, criteria: ["passa"] })).not.toContain("planned.criteria");
  const done = indexWork({ items: [feature, { ...child, status: "accepted" }], executions: [], links: [] });
  expect(resolveTargetMenu({ kind: "planned", item: feature, index: done }).find((item) => item.id === "planned.accept")?.disabled).toBe(false);
  const external = { id: "347", title: "Pagar com Pix", url: "https://dev.azure.com/x/347" } as WorkItem;
  expect(resolveTargetMenu({ kind: "work-item", projectId: "p1", provider: "azure_devops", item: external }).map((item) => item.id))
    .toEqual(["workItem.open", "workItem.copyId", "workItem.copyUrl", "workItem.delegate", "workItem.openInBrowser"]);
});
