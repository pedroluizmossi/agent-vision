import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { sessionDefaults, taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const omp: AgentInfo = { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/usr/bin/omp", available: true };
const claude: AgentInfo = { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/usr/bin/claude", available: true, features: ["live_effort"] };
const failed: Task = { ...taskDefaults,
  id: "dddddddd-2222-3333-4444-555555555555", agent: "claude_code", prompt: "crie as anotações", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "full", status: "failed", failure: "rate_limit", chat: true, created_at: "2026-11-24T00:00:00Z",
  started_at: null, finished_at: null, exit_code: 1, session_id: "s-claude", cost_usd: null, summary: null, retry_of: null, turns: 1,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(path: string, tasks: Task[] = []) {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "task").mockImplementation(async (id) => tasks.find((t) => t.id === id) ?? failed);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([omp]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "claude_code", id: "s-claude", title: "Anotações", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", autonomy: "full" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("a conversa que parou pela cota continua com outro agent, com o histórico", async () => {
  setup(`/chat/${failed.id}`, [failed]);
  const start = vi.spyOn(api, "continueSession").mockResolvedValue({ ...failed, id: "eeeeeeee-2222-3333-4444-555555555555", agent: "omp", status: "queued" });
  fireEvent.click(await screen.findByRole("button", { name: "Continuar com outro agent" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Continuar com outro agent" }));
  expect(dialog.getByText(/recebe o pedido original, os arquivos tocados e as últimas mensagens/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Continuar" }));
  await waitFor(() => expect(start).toHaveBeenCalledWith("claude_code", "s-claude", {
    prompt: "Continue de onde a conversa parou.", autonomy: "full", chat: true, to: "omp",
  }));
});

/** O limite acabou com a resposta, e um comando em segundo plano ainda segura a conversa. */
const held: Task = { ...failed, status: "running", waiting: "background" };
const openMenu = async () => fireEvent.click(await screen.findByRole("button", { name: /^Modelo e esforço/ }));

test("com um comando em segundo plano, a falha já aparece e a troca avisa que ele continua", async () => {
  setup(`/chat/${held.id}`, [held]);
  const why = within(await screen.findByRole("status", { name: "Por que a tarefa falhou" }));
  expect(why.getByText(/Ainda há algo rodando em segundo plano/)).toBeTruthy();
  // Reenviar tomaria o lugar de uma tarefa que ainda está de pé.
  expect(why.queryByRole("button", { name: "Reenviar" })).toBeNull();
  fireEvent.click(await why.findByRole("button", { name: "Continuar com outro agent" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Continuar com outro agent" }));
  expect(dialog.getByRole("note").textContent).toContain("O que o Claude Code deixou em segundo plano continua rodando");
  // A mesma CLI abriria um segundo processo na sessão que ainda está de pé.
  fireEvent.click(dialog.getByRole("combobox", { name: "Continuar com" }));
  expect(await screen.findByRole("option", { name: "Oh My Pi" })).toBeTruthy();
  expect(screen.queryByRole("option", { name: /retoma a sessão/ })).toBeNull();
});

test("o menu do modelo também troca de agent, sem o aviso numa conversa parada", async () => {
  setup(`/chat/${failed.id}`, [failed]);
  await openMenu();
  fireEvent.click(await screen.findByRole("menuitem", { name: "Continuar com outro agent" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Continuar com outro agent" }));
  expect(dialog.queryByRole("note")).toBeNull();
});

test.each([
  ["trabalhando", { status: "running", failure: null }, /Disponível quando o agent terminar/],
  ["em worktree", { worktree: { repo: "/r", name: "av-1", path: "/w", dir: "/w", branch: "av/1", base: "abc", commit: null, state: "active", start_unknown: false, trail: [], published: [], cleanup_pending: false } }, /numa conversa em worktree/],
])("o menu diz por que não troca: %s", async (_, change, reason) => {
  const task = { ...failed, ...change } as Task;
  setup(`/chat/${task.id}`, [task]);
  // Só quem muda o esforço com a resposta em andamento tem o menu nessa hora.
  vi.mocked(api.agents).mockResolvedValue([claude, omp]);
  await openMenu();
  const item = await screen.findByRole("menuitem", { name: /^Continuar com outro agent/ });
  expect(item.textContent).toMatch(reason);
  expect(item.getAttribute("aria-disabled")).toBe("true");
});
