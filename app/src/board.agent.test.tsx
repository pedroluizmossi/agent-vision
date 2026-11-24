import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const now = new Date().toISOString();

function makeTask(id: string, status: Task["status"], extra: Partial<Task> = {}): Task {
  return {
    id,
    agent: "claude_code",
    prompt: `prompt de ${id}`,
    cwd: project.path,
    role: id,
    model: null,
    autonomy: "read_only",
    status,
    created_at: now,
    started_at: now,
    finished_at: status === "running" || status === "queued" ? null : now,
    exit_code: null,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const running = makeTask("migrador", "running");
const failed = makeTask("testador", "failed", { summary: "os testes quebraram" });
const completed = makeTask("revisor", "completed", { summary: "tudo certo", cost_usd: 0.5 });
const retriedFailure = makeTask("antiga", "failed");
const retry = makeTask("refeita", "completed", { retry_of: retriedFailure.id, cost_usd: 0.25 });
const outside = makeTask("avulsa", "completed", { cwd: "/outra-pasta" });
const tasks = [running, failed, completed, retriedFailure, retry, outside];

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", path: null, available: false },
];

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

let approve = false;
const agent = createAgent({ allow: (step) => !step.confirm || approve });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  approve = false;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 2, running: 1, completed: 9, failed: 2, cancelled: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

const visible = () => agent.snapshot().filter((entry) => !entry.offPage && entry.component !== "more");

test("a tela inicial resume o dia e separa o que está rodando do que precisa de atenção", async () => {
  const router = renderApp("/");
  await screen.findByRole("heading", { name: "Visão geral" });
  await screen.findByText("conectado");

  const stats = within(screen.getByRole("region", { name: "Resumo" }));
  const stat = (label: string) => within(stats.getByText(label).parentElement!);
  expect(stat("Rodando agora").getByText("1")).toBeTruthy();
  expect(stat("Rodando agora").getByText("2 na fila")).toBeTruthy();
  expect(stat("Concluídas hoje").getByText("3")).toBeTruthy();
  expect(stat("Concluídas hoje").getByText("9 no total")).toBeTruthy();
  expect(stat("Falhas hoje").getByText("2")).toBeTruthy();
  expect(stat("Custo hoje").getByText("em 2 tarefas")).toBeTruthy();
  expect(stat("Custo hoje").getByText(/0,75/)).toBeTruthy();

  const active = within(screen.getByRole("region", { name: "Em andamento" }));
  expect(active.getAllByRole("listitem")).toHaveLength(1);
  expect(active.getByRole("link", { name: "Abrir migrador" })).toBeTruthy();

  const attention = within(screen.getByRole("region", { name: "Precisa de atenção" }));
  expect(attention.getAllByRole("listitem")).toHaveLength(1);
  expect(attention.getByText("os testes quebraram")).toBeTruthy();
  expect(attention.queryByText("antiga")).toBeNull();

  const recent = within(screen.getByRole("region", { name: "Concluídas recentemente" }));
  expect(recent.getAllByRole("listitem")).toHaveLength(3);

  const cli = within(screen.getByRole("region", { name: "Agents" }));
  expect(cli.getByText("instalado")).toBeTruthy();
  expect(cli.getByText("não encontrado (codex)")).toBeTruthy();

  fireEvent.click(within(screen.getByRole("region", { name: "Projetos" })).getByRole("link", { name: "Quadro de projeto" }));
  await screen.findByRole("heading", { name: "Quadro" });
  expect(router.state.location.pathname).toBe("/board/p1");
});

test("um agent reenvia uma falha pela tela inicial e só cancela com aprovação", async () => {
  renderApp("/");
  await screen.findByRole("heading", { name: "Visão geral" });
  await screen.findByText("conectado");

  const components = visible();
  for (const entry of components) {
    expect(entry.label, `${entry.component} ${entry.ref} sem nome`).toBeTruthy();
  }
  const labels = components.map((entry) => entry.label);
  for (const label of ["Início", "Quadro", "Ver tudo no quadro", "Cancelar migrador", "Reenviar testador"]) {
    expect(labels, `${label} não aparece para o agent`).toContain(label);
  }
  expect(screen.getByRole("link", { name: "Início" }).getAttribute("aria-current")).toBe("page");
  expect(screen.getByRole("link", { name: "Quadro" }).getAttribute("aria-current")).toBeNull();

  const retried = vi.spyOn(api, "retry").mockResolvedValue(makeTask("nova", "queued", { retry_of: failed.id }));
  const again = await agent.act({ steps: [{ ref: "Reenviar testador", action: "press" }] });
  expect(again.ok, again.error?.message).toBe(true);
  await waitFor(() => expect(retried).toHaveBeenCalledWith(failed.id));

  const cancelled = vi.spyOn(api, "cancel").mockResolvedValue();
  const cancel = { steps: [{ ref: "Cancelar migrador", action: "press" }] };
  expect((await agent.act(cancel)).ok).toBe(false);
  expect(cancelled).not.toHaveBeenCalled();
  approve = true;
  const result = await agent.act(cancel);
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(cancelled).toHaveBeenCalledWith(running.id));
});

test("o quadro distribui as tarefas por estado e filtra por projeto", async () => {
  const router = renderApp("/board");
  await screen.findByRole("heading", { name: "Quadro" });
  await screen.findByRole("group", { name: "Tarefas por estado" });
  const column = (name: string) =>
    within(within(screen.getByRole("group", { name: "Tarefas por estado" })).getByRole("list", { name }));
  await waitFor(() => expect(column("Rodando").getAllByRole("listitem")).toHaveLength(1));
  expect(column("Rodando").getByRole("link", { name: "migrador" })).toBeTruthy();
  expect(column("Falhou").getAllByRole("listitem")).toHaveLength(2);
  expect(column("Concluída").getAllByRole("listitem")).toHaveLength(3);
  expect(column("Na fila").queryAllByRole("listitem")).toHaveLength(0);
  expect(column("Cancelada").queryAllByRole("listitem")).toHaveLength(0);
  expect(within(screen.getByRole("region", { name: "Concluída" })).getByText("3 de 9")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Quadro" }).getAttribute("aria-current")).toBe("page");

  const filtered = await agent.act({ steps: [{ ref: "Mostrar tarefas de", action: "setValue", args: ["p1"] }] });
  expect(filtered.ok, filtered.error?.message).toBe(true);
  await waitFor(() => expect(router.state.location.pathname).toBe("/board/p1"));
  await waitFor(() => expect(column("Concluída").getAllByRole("listitem")).toHaveLength(2));
  expect(column("Concluída").queryByRole("link", { name: "avulsa" })).toBeNull();
  expect(within(screen.getByRole("region", { name: "Concluída" })).getByText("2")).toBeTruthy();

  fireEvent.click(column("Concluída").getByRole("link", { name: "revisor" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${completed.id}`));
});

test("o menu do cartão reenvia tarefas paradas e cancela as ativas só com aprovação", async () => {
  renderApp("/board");
  await screen.findByRole("heading", { name: "Quadro" });
  await screen.findByRole("link", { name: "migrador" });
  await screen.findByText("conectado");

  for (const entry of visible()) {
    expect(entry.label, `${entry.component} ${entry.ref} sem nome`).toBeTruthy();
  }

  const retried = vi.spyOn(api, "retry").mockResolvedValue(makeTask("nova", "queued", { retry_of: failed.id }));
  fireEvent.click(screen.getByRole("button", { name: "Ações de testador" }));
  expect(screen.queryByRole("menuitem", { name: "Cancelar" })).toBeNull();
  fireEvent.click(await screen.findByRole("menuitem", { name: "Reenviar como nova" }));
  await waitFor(() => expect(retried).toHaveBeenCalledWith(failed.id));

  const cancelled = vi.spyOn(api, "cancel").mockResolvedValue();
  const cancel = { steps: [{ ref: "Ações de migrador", action: "press", args: ["Cancelar"] }] };
  expect((await agent.act(cancel)).ok).toBe(false);
  expect(cancelled).not.toHaveBeenCalled();
  approve = true;
  const result = await agent.act(cancel);
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(cancelled).toHaveBeenCalledWith(running.id));
});
