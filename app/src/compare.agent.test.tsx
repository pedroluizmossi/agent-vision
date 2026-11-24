import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskReview } from "@/api";
import { createAppRouter } from "@/router";

const wt = (id: string) => ({ repo: "/p", name: id, path: `/w/${id}`, dir: `/w/${id}`, branch: `av/${id}`, base: "abc", commit: null, state: "active" as const });
const first: Task = {
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "corrigir o login",
  cwd: "/p",
  role: null,
  model: "opus",
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:02:00Z",
  exit_code: 0,
  session_id: null,
  cost_usd: 0.8,
  summary: "Mudei o **hash**.",
  retry_of: null,
  turns: 2,
  worktree: wt("aaaa"),
};
const second: Task = { ...first, id: "bbbbbbbb-2222-3333-4444-555555555555", agent: "codex", model: null, cost_usd: 0.3, summary: "Troquei a sessão.", retry_of: first.id, turns: 1, worktree: wt("bbbb") };
const file = (path: string, additions: number) => ({ path, old_path: null, change: "modified" as const, additions, deletions: 1, binary: false, truncated: false, patch: "" });
const review = (files: ReturnType<typeof file>[]): TaskReview => ({ files, omitted: 0, additions: 0, deletions: 0, target_branch: "main" });

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("compara duas tentativas lado a lado a partir da tarefa", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([second, first]);
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === first.id ? first : second));
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockImplementation(async (id) => [id === first.id ? first : second]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 2, failed: 0, cancelled: 0, review: 2 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "taskReview").mockImplementation(async (id) =>
    id === first.id ? review([file("src/a.ts", 3), file("src/b.ts", 1)]) : review([file("src/a.ts", 5), file("src/c.ts", 2)]),
  );
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${first.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("link", { name: "Comparar" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/compare"));
  expect(router.state.location.search).toMatchObject({ a: first.id, b: second.id });
  const left = within(await screen.findByRole("article", { name: "Tarefa A" }));
  const right = within(screen.getByRole("article", { name: "Tarefa B" }));
  expect(await left.findByText("hash")).toBeTruthy();
  expect(await right.findByText("Troquei a sessão.")).toBeTruthy();
  expect(right.getByText("Padrão da CLI")).toBeTruthy();
  const table = within(await screen.findByRole("table"));
  await waitFor(() => expect(table.getAllByRole("row")).toHaveLength(4));
  expect(table.getAllByRole("row")[3].textContent).toContain("src/c.ts—+2 −1");
});
