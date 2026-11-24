import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task, type TaskReview, type TaskWorktree } from "@/api";
import { createAppRouter } from "@/router";

const worktree: TaskWorktree = {
  repo: "/home/dev/projeto",
  name: "av-11111111",
  path: "/dados/worktrees/av-11111111",
  dir: "/dados/worktrees/av-11111111",
  branch: "av/av-11111111",
  base: "abc",
  commit: null,
  state: "active",
};

const task: Task = {
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "troque o título",
  cwd: "/home/dev/projeto",
  role: "implementador",
  model: null,
  autonomy: "edit",
  isolated: true,
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: null,
  summary: "Feito.",
  retry_of: null,
  turns: 1,
  worktree,
};

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const review: TaskReview = {
  files: [
    {
      path: "src/titulo.ts",
      old_path: null,
      change: "modified",
      additions: 1,
      deletions: 1,
      binary: false,
      truncated: false,
      patch: "diff --git a/src/titulo.ts b/src/titulo.ts\n--- a/src/titulo.ts\n+++ b/src/titulo.ts\n@@ -1 +1 @@\n-export const titulo = \"antigo\";\n+export const titulo = \"novo\";\n",
    },
  ],
  omitted: 0,
  additions: 1,
  deletions: 1,
  target_branch: "main",
};

let socket: FakeSocket;
class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    socket = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 1, failed: 0, cancelled: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test("revisa o diff da worktree e mescla só depois de confirmar", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  const merge = vi
    .spyOn(api, "mergeWorktree")
    .mockResolvedValue({ ...task, worktree: { ...worktree, state: "merged", commit: "def" } });
  renderApp();
  await screen.findByRole("heading", { name: "implementador" });
  expect(screen.getByText("av/av-11111111")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Revisar mudanças" }));
  const dialog = await screen.findByRole("dialog", { name: "Mudanças desta tarefa" });
  const files = await within(dialog).findByRole("list", { name: "Arquivos alterados" });
  expect(within(files).getByText("src/titulo.ts")).toBeTruthy();
  expect(within(files).getByText('+export const titulo = "novo";')).toBeTruthy();
  expect(within(files).queryByText(/diff --git/)).toBeNull();

  fireEvent.click(within(dialog).getByRole("button", { name: "Mesclar em main" }));
  const confirm = await screen.findByRole("alertdialog", { name: "Mesclar estas mudanças?" });
  expect(merge).not.toHaveBeenCalled();
  fireEvent.click(within(confirm).getByRole("button", { name: "Mesclar" }));
  await waitFor(() => expect(merge).toHaveBeenCalledWith(task.id));

  // Mesclada: a worktree sumiu, então não dá para continuar a conversa nem abrir o terminal.
  await screen.findByText("av/av-11111111 (mesclada)");
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" }).disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Abrir no terminal" })).toBeNull();
});

test("descartar pede confirmação e não oferece merge sem arquivos alterados", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue({ ...review, files: [], additions: 0, deletions: 0 });
  const discard = vi
    .spyOn(api, "discardWorktree")
    .mockResolvedValue({ ...task, worktree: { ...worktree, state: "discarded" } });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Revisar mudanças" }));
  const dialog = await screen.findByRole("dialog", { name: "Mudanças desta tarefa" });
  await within(dialog).findByText(/Arquivos alterados: 0/);
  expect(within(dialog).getByRole<HTMLButtonElement>("button", { name: "Mesclar em main" }).disabled).toBe(true);

  fireEvent.click(within(dialog).getByRole("button", { name: "Descartar" }));
  const confirm = await screen.findByRole("alertdialog", { name: "Descartar estas mudanças?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Descartar" }));
  await waitFor(() => expect(discard).toHaveBeenCalledWith(task.id));
  await waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Revisar mudanças" }).disabled).toBe(true),
  );
});

test("avisa pelo sistema quando a tarefa termina com a janela fora de foco", async () => {
  const shown: { title: string; body?: string }[] = [];
  class FakeNotification {
    static permission = "granted";
    static requestPermission = vi.fn();
    constructor(title: string, options?: { body?: string }) {
      shown.push({ title, body: options?.body });
    }
  }
  vi.stubGlobal("Notification", FakeNotification);
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  const running: Task = { ...task, status: "running", finished_at: null, worktree: null };
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "task").mockResolvedValue(running);
  renderApp();
  await screen.findByRole("heading", { name: "implementador" });
  await screen.findByText("conectado");
  const send = (data: Task) => act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data }) }));

  send({ ...running, status: "completed" });
  expect(shown).toEqual([{ title: "Claude Code terminou a tarefa", body: "implementador" }]);

  // Uma tarefa que já estava parada não avisa de novo.
  send({ ...running, status: "completed", summary: "outra vez" });
  expect(shown).toHaveLength(1);

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifications: false }));
  send({ ...running, status: "running" });
  send({ ...running, status: "failed" });
  expect(shown).toHaveLength(1);
});

const claude = { kind: "claude_code" as const, label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };

async function openDelegate() {
  vi.spyOn(api, "agents").mockResolvedValue([claude]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  renderApp();
  await screen.findByText("conectado");
  fireEvent.click(screen.getByRole("button", { name: /Delegar tarefa/ }));
  return screen.findByRole("dialog", { name: "Delegar tarefa" });
}

test("delegar com isolamento envia isolated", async () => {
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0,
    head: { id: "abc", short_id: "abc", summary: "primeiro", author: "Dev", time: "2026-11-24T00:00:00Z" },
  });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "nova", status: "queued" });
  const dialog = await openDelegate();
  fireEvent.click(within(dialog).getByRole("switch", { name: "Isolar numa worktree" }));
  fireEvent.input(within(dialog).getByRole("textbox", { name: "Instruções" }), { target: { value: "troque o título" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ isolated: true, cwd: project.path })));
});

test("isolamento fica indisponível fora de um repositório git", async () => {
  const dialog = await openDelegate();
  await within(dialog).findByText("Precisa de um repositório git com pelo menos um commit.");
  expect(within(dialog).getByRole<HTMLButtonElement>("switch", { name: "Isolar numa worktree" }).disabled).toBe(true);
});
