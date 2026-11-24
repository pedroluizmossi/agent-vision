import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";

const base: Task = {
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/p", role: null, model: null,
  autonomy: "edit", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: new Date().toISOString(), finished_at: null,
  exit_code: null, session_id: null, cost_usd: 0.12, summary: null, retry_of: null, turns: 1,
};
const sub: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "revisar a migração", parent_id: base.id, root_id: base.id };
const done: Task = { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "já terminou", status: "completed" };
const ev = (task: string, seq: number, e: object) => ({ task_id: task, seq, ts: "2026-11-24T00:00:00Z", ...e }) as TaskEvent;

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
