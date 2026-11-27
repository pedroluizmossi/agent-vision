import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";
import { sessionDefaults } from "@/test/fixtures";

const agent = createAgent();

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "agora rode os testes",
  cwd: "/projetos/meu app",
  role: null,
  model: null,
  autonomy: "read_only",
  status: "queued",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: "s-local",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

afterEach(() => {
  localStorage.clear();
  panel.reload();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 1, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "claude_code", id: "s-local", title: "Ajustar o login", cwd: "/projetos/meu app", updated_at_ms: Date.now() - 60_000, archived: false }],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  const start = vi.spyOn(api, "continueSession").mockResolvedValue(task);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", autonomy: "read_only" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/sessions/claude_code/s-local"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { start, router };
}

async function openDialog() {
  fireEvent.click(await screen.findByRole("button", { name: "Continuar sessão" }));
  return within(await screen.findByRole("dialog", { name: "Continuar esta sessão" }));
}

async function type(text: string) {
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Próxima instrução", action: "setValue", args: [text] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
}

test("sessão local continua como tarefa do daemon", async () => {
  const { start, router } = setup();
  const dialog = await openDialog();
  fireEvent.click(dialog.getByRole("radio", { name: "Tarefa" }));
  expect(dialog.getByRole("radio", { name: "Somente leitura" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(dialog.getByRole("radio", { name: "Pode editar" }));
  await type("agora rode os testes");
  fireEvent.click(dialog.getByRole("button", { name: "Continuar" }));
  await waitFor(() =>
    expect(start).toHaveBeenCalledWith("claude_code", "s-local", { prompt: "agora rode os testes", autonomy: "edit", chat: false }),
  );
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${task.id}`));
  expect(JSON.parse(localStorage.getItem("av.continueTarget")!)).toBe("task");
});

test("sessão local continua como chat do painel, sem sair da sessão", async () => {
  const { start, router } = setup();
  const dialog = await openDialog();
  expect(dialog.getByRole("radio", { name: "Chat do painel" }).getAttribute("aria-checked")).toBe("true");
  await type("continue daqui");
  fireEvent.click(dialog.getByRole("button", { name: "Continuar" }));
  await waitFor(() =>
    expect(start).toHaveBeenCalledWith("claude_code", "s-local", { prompt: "continue daqui", autonomy: "read_only", chat: true }),
  );
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.layout.windows")!).visible.bottom).toBe("console"));
  const saved = JSON.parse(localStorage.getItem("av.layout.panel")!);
  expect(saved.tabs).toContainEqual(expect.objectContaining({ kind: "chat", taskId: task.id }));
  expect(router.state.location.pathname).toBe("/sessions/claude_code/s-local");
});
