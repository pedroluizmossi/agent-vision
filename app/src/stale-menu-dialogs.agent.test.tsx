import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

class FakeSocket {
  static last: FakeSocket;
  readyState = 1;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
}

const running: Task = { ...taskDefaults,
  id: "22222222-0000-0000-0000-000000000002",
  agent: "codex",
  prompt: "rode os testes",
  cwd: "/home/dev/app",
  status: "running",
  created_at: "2026-11-24T08:00:00Z",
  started_at: "2026-11-24T08:00:00Z",
  finished_at: null,
  turns: 1,
  autonomy: "full",
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
};

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([running]);
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "task").mockResolvedValue(running);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
}

test("o diálogo de cancelar aberto pelo menu trava quando a tarefa termina enquanto ele está aberto", async () => {
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue(undefined as never);
  renderApp();
  await screen.findByRole("region", { name: "Agora" });
  await act(async () => void runAction("task.cancel", { kind: "task", task: running }, "menu"));
  const confirm = await screen.findByRole("button", { name: "Cancelar tudo" });
  expect((confirm as HTMLButtonElement).disabled).toBe(false);
  const done = { ...running, status: "completed" as const, finished_at: "2026-11-24T08:05:00Z", exit_code: 0 };
  vi.mocked(api.task).mockResolvedValue(done);
  act(() => FakeSocket.last.onmessage!({ data: JSON.stringify({ kind: "task_updated", data: done }) }));
  await vi.waitFor(() => expect((screen.getByRole("button", { name: "Cancelar tudo" }) as HTMLButtonElement).disabled).toBe(true));
  expect(cancel).not.toHaveBeenCalled();
});
