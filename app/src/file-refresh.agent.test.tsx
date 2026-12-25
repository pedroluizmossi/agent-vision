// O arquivo aberto, o original do diff e a árvore acompanham o que o agent muda, sem reabrir a tela.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type FileDiff, type Project, type Task, type TaskReview } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const task: Task = {
  ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "troque o título", cwd: project.path,
  role: null, model: null, autonomy: "full", isolated: true, status: "running", created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z", finished_at: null, exit_code: null, session_id: "s1", cost_usd: null,
  summary: null, retry_of: null, turns: 1,
  worktree: {
    repo: project.path, name: "av-1", path: "/dados/worktrees/av-1", dir: "/dados/worktrees/av-1", branch: "av/1",
    base: "abc", commit: null, state: "active",
  },
};
const shared: Task = { ...task, isolated: false, worktree: null };

const diff = (text: string, over: Partial<FileDiff> = {}): FileDiff => ({
  path: "src/a.ts", old_path: null, change: "modified", additions: 1, deletions: 1, binary: false, truncated: false,
  patch: `@@ -1 +1 @@\n-antes\n+${text}\n`, ...over,
});
const reviewOf = (...files: FileDiff[]): TaskReview => ({
  files, omitted: 0, additions: files.length, deletions: files.length, target_branch: "main",
});

/** Os observadores de visibilidade abertos: `show` diz a todos se o que observam está à vista. */
const observers = new Set<(seen: boolean) => void>();
const show = (seen: boolean) => act(() => observers.forEach((notify) => notify(seen)));
const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => {
  vi.restoreAllMocks();
  vi.useFakeTimers({ shouldAdvanceTime: true });
  observers.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: true }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.stubGlobal("IntersectionObserver", class {
    notify: (seen: boolean) => void;
    constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
      this.notify = (isIntersecting) => callback([{ isIntersecting }]);
    }
    observe() { observers.add(this.notify); }
    unobserve() {}
    disconnect() { observers.delete(this.notify); }
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  localStorage.clear();
});

function openApp(opened: Task, tab?: { mode: "view" | "diff" }) {
  vi.spyOn(api, "tasks").mockResolvedValue([opened]);
  vi.spyOn(api, "task").mockResolvedValue(opened);
  if (tab) {
    localStorage.setItem("av.workspace", JSON.stringify({
      v: 1,
      items: {
        [opened.id]: { filesOpen: true, tab: "changed", files: [{ path: "src/a.ts", mode: tab.mode }], active: "src/a.ts", message: "", touched: 1 },
      },
    }));
  }
  // Como no app: nada é relido sozinho, a não ser por quem pede.
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity, refetchOnWindowFocus: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${opened.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

const editor = () => screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Ver src/a.ts" });

test("a mudança do agent aparece no texto e no diff, mesmo com as mesmas contagens de linhas", async () => {
  const list = vi.spyOn(api, "taskReview").mockResolvedValue(reviewOf(diff("um")));
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "um\n" });
  const base = vi.spyOn(api, "taskFileBase").mockResolvedValue("antes\n");
  openApp(task, { mode: "view" });
  await waitFor(async () => expect((await editor()).value).toBe("um\n"));

  read.mockResolvedValue({ text: "dois\n" });
  list.mockResolvedValue(reviewOf(diff("dois")));
  await pass(4100);
  await waitFor(async () => expect((await editor()).value).toBe("dois\n"));

  fireEvent.click(within(screen.getByRole("region", { name: "Arquivos abertos" })).getByRole("button", { name: "Ver diff" }));
  expect((await screen.findByTestId("diff-original")).textContent).toBe("antes\n");
  read.mockResolvedValue({ text: "três\n" });
  base.mockResolvedValue("antes, em outro commit\n");
  list.mockResolvedValue(reviewOf(diff("três")));
  await pass(4100);
  await waitFor(async () => expect((await editor()).value).toBe("três\n"));
  expect(screen.getByTestId("diff-original").textContent).toBe("antes, em outro commit\n");
});

test("com a mudança parada, o arquivo aberto não é relido", async () => {
  const list = vi.spyOn(api, "taskReview").mockImplementation(async () => reviewOf(diff("um")));
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "um\n" });
  openApp(task, { mode: "view" });
  await editor();
  show(true);
  await pass(100);
  const [reads, lists] = [read.mock.calls.length, list.mock.calls.length];
  await pass(13_000);
  expect(list.mock.calls.length).toBeGreaterThan(lists);
  expect(read.mock.calls.length).toBe(reads);
});

test.each([
  ["na pasta compartilhada", shared, reviewOf()],
  ["fora da lista de mudanças (ignorado pelo git)", task, reviewOf()],
  ["com o patch cortado", task, reviewOf(diff("um", { truncated: true }))],
])("%s, relê por intervalo só com o arquivo à vista", async (_name, opened, changes) => {
  vi.spyOn(api, "taskReview").mockResolvedValue(changes);
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "um\n" });
  openApp(opened, { mode: "view" });
  await editor();
  show(false);
  await pass(100);
  const hidden = read.mock.calls.length;
  await pass(13_000);
  expect(read.mock.calls.length).toBe(hidden);

  show(true);
  read.mockResolvedValue({ text: "dois\n" });
  await pass(4100);
  await waitFor(async () => expect((await editor()).value).toBe("dois\n"));

  show(false);
  const seen = read.mock.calls.length;
  await pass(13_000);
  expect(read.mock.calls.length).toBe(seen);
});

test("a nova leitura que falha avisa e mantém o texto; a seguinte recupera", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(reviewOf());
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "um\n" });
  openApp(shared, { mode: "view" });
  await editor();
  show(true);
  read.mockRejectedValue(new Error("arquivo sumiu"));
  await pass(4100);
  const panel = within(screen.getByRole("region", { name: "Arquivos abertos" }));
  expect((await panel.findByRole("alert")).textContent).toBe("arquivo sumiu");
  expect((await editor()).value).toBe("um\n");
  read.mockResolvedValue({ text: "voltou\n" });
  await pass(4100);
  await waitFor(async () => expect((await editor()).value).toBe("voltou\n"));
  expect(panel.queryByRole("alert")).toBeNull();
});

test("o arquivo apagado com a aba aberta passa a mostrar o que saiu", async () => {
  const list = vi.spyOn(api, "taskReview").mockResolvedValue(reviewOf(diff("um")));
  vi.spyOn(api, "taskFile").mockResolvedValue({ text: "um\n" });
  vi.spyOn(api, "taskFileBase").mockResolvedValue("antes\n");
  openApp(task, { mode: "view" });
  await waitFor(async () => expect((await editor()).value).toBe("um\n"));
  list.mockResolvedValue(reviewOf(diff("", { change: "deleted", additions: 0 })));
  await pass(4100);
  expect((await screen.findByTestId("diff-original")).textContent).toBe("antes\n");
  expect((await editor()).value).toBe("");
});

test("a árvore mostra o arquivo criado pelo agent e não acusa a pasta apagada", async () => {
  const list = vi.spyOn(api, "taskReview").mockResolvedValue(reviewOf());
  const dirs = vi.spyOn(api, "taskFiles").mockImplementation(async (_id, path) => ({
    entries: path ? [{ name: "a.ts", directory: false }] : [{ name: "src", directory: true }], truncated: false,
  }));
  openApp(task);
  const panel = within(await screen.findByRole("complementary", { name: "Arquivos" }));
  fireEvent.click(panel.getByRole("tab", { name: "Todos" }));
  fireEvent.click(within(await panel.findByRole("treeitem", { name: "src" })).getByText("src"));
  await panel.findByRole("treeitem", { name: "a.ts" });

  dirs.mockImplementation(async (_id, path) => {
    if (path) throw new Error("pasta não existe");
    return { entries: [{ name: "novo.ts", directory: false }], truncated: false };
  });
  list.mockResolvedValue(reviewOf(diff("x", { path: "novo.ts", change: "added" }), diff("", { change: "deleted" })));
  await pass(4100);
  expect(await panel.findByRole("treeitem", { name: "novo.ts" })).toBeTruthy();
  expect(panel.queryByRole("treeitem", { name: "src" })).toBeNull();
  expect(panel.queryByRole("alert")).toBeNull();
});
