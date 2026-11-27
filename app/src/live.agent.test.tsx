import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ActiveSession, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { activeSessionDefaults, taskDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/p", role: null, model: null,
  autonomy: "edit", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: new Date().toISOString(), finished_at: null,
  exit_code: null, session_id: null, cost_usd: 0.12, summary: null, retry_of: null, turns: 1,
};
const sub: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "revisar a migração", parent_id: base.id, root_id: base.id };
const done: Task = { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "já terminou", status: "completed" };
const ev = (task: string, seq: number, e: object) => ({ task_id: task, seq, ts: "2026-11-24T00:00:00Z", ...e }) as TaskEvent;

function setup(tasks: Task[], sessions: ActiveSession[] = []) {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  const active = vi.spyOn(api, "activeSessions").mockResolvedValue(sessions);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/live"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, active };
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("o mural mostra a atividade das tarefas ativas e esconde subtarefas se pedir", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([base, sub, done]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 2, completed: 1, failed: 0, cancelled: 0, review: 0 });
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
  await waitFor(() => expect(within(wall).getAllByRole("listitem", { name: /migrar o banco|revisar a migração/ })).toHaveLength(2));
  const card = within(within(wall).getByRole("listitem", { name: "migrar o banco" }));
  expect(await card.findByText("sem atividade há 25 min")).toBeTruthy();
  expect(await card.findByText("sqlx migrate run", { exact: false })).toBeTruthy();
  expect(card.getByText("Migração aplicada.")).toBeTruthy();
  expect(within(wall).queryByRole("listitem", { name: "já terminou" })).toBeNull();

  fireEvent.click(screen.getByRole("switch", { name: "Incluir subtarefas" }));
  await waitFor(() => expect(within(wall).queryByRole("listitem", { name: "revisar a migração" })).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.live.subtasks")!)).toBe(false);
});

test("sem nada rodando, o mural convida a delegar e lista as últimas que terminaram", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const failed: Task = { ...base, id: "dddddddd-2222-3333-4444-555555555555", prompt: "deu errado", status: "failed", finished_at: "2026-11-24T02:00:00Z" };
  const ok: Task = { ...done, finished_at: "2026-11-24T01:00:00Z" };
  const { router } = setup([ok, failed]);
  const delegate = vi.fn();
  window.addEventListener("av:command", delegate);

  const heading = await screen.findByRole("heading", { name: "Nada rodando agora" });
  expect(screen.queryByRole("switch", { name: "Incluir subtarefas" })).toBeNull();
  const recent = screen.getByRole("list", { name: "Terminadas há pouco" });
  const links = within(recent).getAllByRole("link");
  expect(links.map((l) => l.textContent)).toEqual([expect.stringContaining("deu errado"), expect.stringContaining("já terminou")]);
  expect(links[0].textContent).toContain("Falhou");

  fireEvent.click(within(heading.parentElement!).getByRole("button", { name: "Delegar tarefa" }));
  window.removeEventListener("av:command", delegate);
  expect(delegate.mock.calls.some(([e]) => (e as CustomEvent).detail.command === "delegate")).toBe(true);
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
  expect(card.getByText("Bash npm test")).toBeTruthy();
  expect(card.getByText("meu app")).toBeTruthy();
  expect(card.getByText("opus")).toBeTruthy();
  expect(card.getByText(/^aberta há 5 min/)).toBeTruthy();
  expect(active).toHaveBeenCalledWith(15);
  expect(screen.getByText(/últimos 15 minutos/)).toBeTruthy();
  expect(screen.queryByRole("switch", { name: "Incluir subtarefas" })).toBeNull();

  fireEvent.click(card.getByRole("link", { name: /Corrigir o login/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s1"));
});
