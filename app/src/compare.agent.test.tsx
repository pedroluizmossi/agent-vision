import { chooseMore } from "@/test/task-actions";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskReview } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const wt = (id: string) => ({ repo: "/p", name: id, path: `/w/${id}`, dir: `/w/${id}`, branch: `av/${id}`, base: "abc", commit: null, state: "active" as const });
const first: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "corrigir o login",
  cwd: "/p",
  role: null,
  model: "opus",
  autonomy: "edit",
  status: "review",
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
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 0, review: 2 });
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

  await chooseMore("Comparar");
  await waitFor(() => expect(router.state.location.pathname).toBe("/compare"));
  expect(router.state.location.search).toMatchObject({ ids: `${first.id},${second.id}` });
  const left = within(await screen.findByRole("article", { name: "Tarefa A" }));
  const right = within(screen.getByRole("article", { name: "Tarefa B" }));
  expect(await left.findByText("hash")).toBeTruthy();
  expect(await right.findByText("Troquei a sessão.")).toBeTruthy();
  expect(right.getByText("Padrão da CLI")).toBeTruthy();
  const table = within(await screen.findByRole("table"));
  await waitFor(() => expect(table.getAllByRole("row")).toHaveLength(5));
  expect(table.getAllByRole("row")[3].textContent).toContain("src/c.ts—+2 −1");
  expect(table.getAllByRole("row")[4].textContent).toContain("Total+4 −2+7 −2");
  const highlights = within(screen.getByRole("region", { name: "Destaques" }));
  expect(highlights.getByText("Menor custo").nextElementSibling?.textContent).toBe("Tarefa B · Codex");
  expect(highlights.getByText("Menos linhas alteradas").nextElementSibling?.textContent).toBe("Tarefa A · Claude Code");
});

test("compara três tarefas, adiciona e remove colunas, mescla uma e descarta as outras", async () => {
  const third: Task = { ...first, id: "cccccccc-2222-3333-4444-555555555555", agent: "omp", model: null, cost_usd: 0.5, summary: "Outra ideia.", retry_of: null, worktree: wt("cccc"), status: "failed", failure: "timeout" };
  const fourth: Task = { ...first, id: "dddddddd-2222-3333-4444-555555555555", prompt: "outra coisa", summary: "Quarta.", worktree: null };
  const all = [first, second, third, fourth];
  vi.spyOn(api, "tasks").mockResolvedValue(all);
  vi.spyOn(api, "task").mockImplementation(async (id) => all.find((x) => x.id === id)!);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1, review: 3 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "taskReview").mockImplementation(async (id) =>
    id === first.id ? review([file("src/a.ts", 3)]) : id === second.id ? review([file("src/a.ts", 5)]) : review([file("src/d.ts", 1)]),
  );
  const merge = vi.spyOn(api, "mergeWorktree").mockImplementation(async (id) => {
    const task = all.find((x) => x.id === id)!;
    return { ...task, status: task.status === "review" ? "completed" : task.status, worktree: { ...task.worktree!, state: "merged" } };
  });
  const discard = vi.spyOn(api, "discardWorktree").mockImplementation(async (id) => {
    const task = all.find((x) => x.id === id)!;
    return { ...task, status: task.status === "review" ? "completed" : task.status, worktree: { ...task.worktree!, state: "discarded" } };
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/compare?ids=${first.id},${second.id},${third.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const c = within(await screen.findByRole("article", { name: "Tarefa C" }));
  expect(await c.findByText("Outra ideia.")).toBeTruthy();
  expect(c.getByText("Tempo máximo atingido.")).toBeTruthy();
  expect(screen.getAllByRole("article")).toHaveLength(3);
  const table = within(await screen.findByRole("table"));
  await waitFor(() => expect(table.getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["Arquivo", "Tarefa A", "Tarefa B", "Tarefa C"]));

  // Adiciona uma quarta coluna (vazia) e chega ao limite.
  const add = screen.getByRole("button", { name: "Adicionar tarefa" });
  fireEvent.click(add);
  expect(screen.getAllByRole("article")).toHaveLength(4);
  expect(within(screen.getByRole("article", { name: "Tarefa D" })).getByText("Escolha uma tarefa para comparar.")).toBeTruthy();
  expect(add).toHaveProperty("disabled", true);
  fireEvent.click(screen.getByRole("button", { name: "Remover Tarefa D" }));
  expect(screen.getAllByRole("article")).toHaveLength(3);

  // Remover uma coluna com tarefa tira o id da URL.
  fireEvent.click(screen.getByRole("button", { name: "Remover Tarefa C" }));
  await waitFor(() => expect(router.state.location.search).toEqual({ ids: `${first.id},${second.id}` }));
  expect(screen.getAllByRole("article")).toHaveLength(2);
  await act(() => router.navigate({ to: "/compare", search: { ids: `${first.id},${second.id},${third.id}` } }));
  await screen.findByRole("article", { name: "Tarefa C" });

  // Mesclar pede confirmação; depois oferece descartar as outras.
  const b = within(screen.getByRole("article", { name: "Tarefa B" }));
  fireEvent.click(await b.findByRole("button", { name: "Mesclar esta" }));
  const confirm = within(await screen.findByRole("alertdialog", { name: "Mesclar Tarefa B?" }));
  expect(merge).not.toHaveBeenCalled();
  fireEvent.click(confirm.getByRole("button", { name: "Mesclar esta" }));
  await waitFor(() => expect(merge).toHaveBeenCalledWith(second.id));
  expect(await b.findByText("Mesclada")).toBeTruthy();
  expect(b.queryByRole("button", { name: "Mesclar esta" })).toBeNull();

  fireEvent.click(await screen.findByRole("button", { name: "Descartar as outras" }));
  const sure = within(await screen.findByRole("alertdialog", { name: "Descartar as outras tentativas?" }));
  expect(sure.getByText(/As worktrees de 2 outras tarefas são apagadas/)).toBeTruthy();
  fireEvent.click(sure.getByRole("button", { name: "Descartar as outras" }));
  await waitFor(() => expect(discard).toHaveBeenCalledTimes(2));
  expect(discard.mock.calls.map(([id]) => id).sort()).toEqual([first.id, third.id]);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Descartar as outras" })).toBeNull());
});
