import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const parent: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "coordena a entrega",
  cwd: "/projetos/meu app",
  model: null,
  autonomy: "edit",
  status: "waiting",
  created_at: "2026-12-02T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};
const child: Task = { ...parent,
  id: "bbbbbbbb-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "implementa o login",
  status: "completed",
  parent_id: parent.id,
  root_id: parent.id,
  summary: "Pergunta: uso a porta 8080 ou 3000?",
  asking: true,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(task: Task) {
  vi.spyOn(api, "tasks").mockResolvedValue([parent, child]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([parent, child]);
  vi.spyOn(api, "deliveries").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1, waiting: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);
}

test("a subtarefa que terminou perguntando mostra a pergunta no cabeçalho", async () => {
  open(child);
  const question = await screen.findByRole("region", { name: "Terminou o turno com uma pergunta" });
  expect(within(question).getByText("Pergunta: uso a porta 8080 ou 3000?")).toBeTruthy();
  expect(within(question).getByText(/A tarefa que delegou recebeu a pergunta/)).toBeTruthy();
  expect(screen.getAllByText("fez uma pergunta").length).toBeGreaterThan(0);
});

test("sem pergunta em aberto, o cabeçalho não mostra o bloco", async () => {
  open(parent);
  await screen.findByRole("heading", { name: /coordena a entrega/ });
  expect(screen.queryByRole("region", { name: "Terminou o turno com uma pergunta" })).toBeNull();
  expect(screen.queryByText("fez uma pergunta")).toBeNull();
});
