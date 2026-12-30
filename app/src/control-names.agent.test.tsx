import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";
import { visibleControl } from "@/test/visible-controls";

const agent = createAgent();
const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const task: Task = {
  ...taskDefaults, id: "task-a", agent: "claude_code", title: "Corrigir login", prompt: "Corrigir login", cwd: project.path,
  autonomy: "full", status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:05:00Z", exit_code: 0, session_id: "s1", cost_usd: 0.01, summary: null, retry_of: null, turns: 1,
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test.each(["/", "/chat", "/chat/task-a", "/tasks/task-a", "/tasks", "/board", "/projects/p1", "/bots", "/usage", "/schedules"])(
  "todo controle de %s tem nome para o leitor de tela e para o agent", async (route) => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
    render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
    await screen.findByRole("main");
    await waitFor(() => expect(client.isFetching()).toBe(0));
    // A área de rolagem não é um controle: só carrega o estado da rolagem.
    const controls = agent.snapshot().filter((entry) => visibleControl(entry) && entry.component !== "scroll-area");
    expect(controls.length).toBeGreaterThan(5);
    expect(controls.filter((entry) => !entry.label)).toEqual([]);
  },
);
