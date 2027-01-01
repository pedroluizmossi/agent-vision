import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const queued: Task = {
  id: "aaaaaaaa-1111-2222-3333-444444444444", agent: "claude_code", prompt: "rodar a migração", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "full", created_at: "2026-11-24T10:00:00Z", started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, retry_of: null,
  status: "failed", failure: "rate_limit", summary: "API Error: 429",
} as Task;

test("falha por limite de uso explica e reenvia", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([queued]);
  vi.spyOn(api, "task").mockResolvedValue(queued);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const retry = vi.spyOn(api, "retry").mockResolvedValue({ ...queued, id: "bbbbbbbb-1111-2222-3333-444444444444", status: "queued", failure: null });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${queued.id}`] }))} /></QueryClientProvider>);
  const hint = await screen.findByRole("status", { name: "Por que a tarefa falhou" });
  expect(hint.textContent).toContain("Limite de uso atingido.");
  fireEvent.click(within(hint).getByRole("button", { name: "Reenviar" }));
  await waitFor(() => expect(retry).toHaveBeenCalledWith(queued.id));
});

test("falha por login abre o terminal na conta em que a tarefa rodou", async () => {
  const loggedOut = { ...queued, failure: "auth", account: "claude-work", session_id: "s1", worktree: null } as Task;
  vi.spyOn(api, "tasks").mockResolvedValue([loggedOut]);
  vi.spyOn(api, "task").mockResolvedValue(loggedOut);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, failed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const account = { detected: true, has_sessions: true, statusline: "none", cache_ttl_effective: "5m", cache_ttl_default: "5m" } as const;
  vi.spyOn(api, "claudeAccounts").mockResolvedValue({ automatic: true, accounts: [
    { ...account, name: "claude", path: "/home/ana/.claude", login: "claude auth login", primary: true },
    { ...account, name: "claude-work", path: "/home/ana/.claude-work", login: "CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login", primary: false },
  ] });
  const run = vi.spyOn(api, "runInTerminal").mockRejectedValue(new Error("sem terminal no teste"));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${loggedOut.id}`] }))} /></QueryClientProvider>);
  const hint = within(await screen.findByRole("status", { name: "Por que a tarefa falhou" }));
  expect(await hint.findByText("CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login")).toBeTruthy();
  // O mais indicado vem primeiro.
  expect(hint.getAllByRole("button").map((b) => b.textContent?.trim())).toEqual(["", "Fazer login", "Reenviar", "Continuar com outro agent"]);
  fireEvent.click(hint.getByRole("button", { name: "Fazer login" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith(expect.objectContaining({ cwd: loggedOut.cwd, command: "CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login" })));
});

test("falha por login no Codex não usa a conta do Claude que já está no cache", async () => {
  const loggedOut = { ...queued, agent: "codex", failure: "auth", session_id: "s1" } as Task;
  vi.spyOn(api, "tasks").mockResolvedValue([loggedOut]);
  vi.spyOn(api, "task").mockResolvedValue(loggedOut);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, failed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const run = vi.spyOn(api, "runInTerminal").mockRejectedValue(new Error("sem terminal no teste"));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  // Uma conversa do Claude Code aberta antes deixa as contas no cache.
  client.setQueryData(["claude-accounts"], { automatic: true, accounts: [
    { name: "claude", path: "/home/ana/.claude", login: "claude auth login", primary: true, detected: true, has_sessions: true, statusline: "none", cache_ttl_effective: "5m", cache_ttl_default: "5m" },
  ] });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${loggedOut.id}`] }))} /></QueryClientProvider>);
  const hint = within(await screen.findByRole("status", { name: "Por que a tarefa falhou" }));
  expect(hint.getByText("codex login")).toBeTruthy();
  fireEvent.click(hint.getByRole("button", { name: "Fazer login" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith(expect.objectContaining({ command: "codex login" })));
});

test("falha por tempo máximo oferece editar e reenviar", async () => {
  const timedOut = { ...queued, failure: "timeout" } as Task;
  vi.spyOn(api, "tasks").mockResolvedValue([timedOut]);
  vi.spyOn(api, "task").mockResolvedValue(timedOut);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, failed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${timedOut.id}`] }))} /></QueryClientProvider>);
  const hint = await screen.findByRole("status", { name: "Por que a tarefa falhou" });
  expect(hint.textContent).toContain("Tempo máximo atingido.");
  expect(within(hint).getByRole("button", { name: "Editar e reenviar" })).toBeTruthy();
  expect(within(hint).queryByRole("button", { name: "Reenviar" })).toBeNull();
});
