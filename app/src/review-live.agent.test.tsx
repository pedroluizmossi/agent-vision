import { act, render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskReview, type TaskWorktree } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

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

const running: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "troque o título",
  cwd: "/home/dev/projeto",
  autonomy: "full",
  isolated: true,
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  session_id: "s1",
  finished_at: null,
  exit_code: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
  worktree,
};
const done: Task = { ...running, status: "review", finished_at: "2026-11-24T00:00:05Z" };

const file = (path: string) => ({
  path, old_path: null, change: "modified" as const, additions: 1, deletions: 0, binary: false, truncated: false,
  patch: `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -0,0 +1 @@\n+linha\n`,
});
const review = (...paths: string[]): TaskReview => ({
  files: paths.map(file), omitted: 0, additions: paths.length, deletions: 0, target_branch: "main",
});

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
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "task").mockResolvedValue(running);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${running.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

/** A tarefa termina o turno, com mais um arquivo na worktree. */
function finish() {
  vi.mocked(api.task).mockResolvedValue(done);
  vi.mocked(api.taskReview).mockResolvedValue(review("src/a.ts", "src/b.ts"));
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: done }) }));
}

test("a revisão aberta durante o turno relê o diff quando a tarefa termina", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review("src/a.ts"));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" }));
  expect(await dialog.findByText("src/a.ts")).toBeTruthy();

  finish();
  // Sem reler, o merge levaria um arquivo que a tela nunca mostrou.
  expect(await dialog.findByText("src/b.ts")).toBeTruthy();
});

test("a revisão aberta por um menu durante o turno libera o merge quando a tarefa termina", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review("src/a.ts"));
  renderApp();
  await screen.findByRole("heading", { name: "troque o título" });
  act(() => void runAction("task.review", { kind: "task", task: running }, "menu"));
  const dialog = within(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" }));
  const merge = await dialog.findByRole<HTMLButtonElement>("button", { name: "Mesclar em main" });
  expect(merge.disabled).toBe(true);

  finish();
  await waitFor(() => expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Mesclar em main" }).disabled).toBe(false));
});

test("os comentários das linhas continuam lá depois de fechar a revisão aberta por um menu", async () => {
  vi.mocked(api.tasks).mockResolvedValue([done]);
  vi.mocked(api.task).mockResolvedValue(done);
  vi.spyOn(api, "taskReview").mockResolvedValue(review("src/a.ts"));
  renderApp();
  await screen.findByRole("heading", { name: "troque o título" });
  const open = async () => {
    act(() => void runAction("task.review", { kind: "task", task: done }, "menu"));
    return within(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" }));
  };

  let dialog = await open();
  fireEvent.click(await dialog.findByRole("button", { name: "Comentar a linha 1" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Comentário em src/a.ts:1" }), { target: { value: "faltou o título" } });
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar comentário" }));
  fireEvent.click(dialog.getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Mudanças desta tarefa" })).toBeNull());

  dialog = await open();
  expect(await dialog.findByText("faltou o título")).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Enviar 1 comentário ao agent" })).toBeTruthy();
});

test("o comentário continua à vista quando o turno seguinte muda ou tira a linha dele", async () => {
  vi.mocked(api.tasks).mockResolvedValue([done]);
  vi.mocked(api.task).mockResolvedValue(done);
  const patch = (body: string): TaskReview => ({ ...review("src/a.ts"), files: [{ ...file("src/a.ts"), patch: `diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n${body}` }] });
  const read = vi.spyOn(api, "taskReview").mockResolvedValue(patch("@@ -0,0 +1 @@\n+linha\n"));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Comentar a linha 1" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Comentário em src/a.ts:1" }), { target: { value: "renomeie isto" } });
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar comentário" }));

  /** Outro turno passa e o diff é relido. */
  const turn = async (body: string, shown: string) => {
    read.mockResolvedValue(patch(body));
    for (const next of [{ ...done, status: "running" as const }, done]) {
      vi.mocked(api.task).mockResolvedValue(next);
      // O cache avisa a tela no tique seguinte: sem esperar, o "executando" nem chega a ser visto.
      await act(async () => {
        socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: next }) });
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
    }
    await dialog.findByText(shown, { normalizer: (text) => text.trim() });
  };

  // A linha desceu: o comentário vai com ela.
  await turn("@@ -0,0 +1,2 @@\n+nova\n+linha\n", "+nova");
  expect(dialog.getByText("renomeie isto")).toBeTruthy();
  // A linha saiu: o comentário ainda será enviado, então precisa aparecer para poder ser tirado.
  await turn("@@ -0,0 +1 @@\n+outra\n", "+outra");
  expect(dialog.getByText("renomeie isto")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Remover o comentário da linha 1" }));
  expect(dialog.queryByText("renomeie isto")).toBeNull();
});

test("o comentário de um arquivo que saiu do diff continua à vista, para ser tirado", async () => {
  vi.mocked(api.tasks).mockResolvedValue([done]);
  vi.mocked(api.task).mockResolvedValue(done);
  const read = vi.spyOn(api, "taskReview").mockResolvedValue(review("src/a.ts", "src/b.ts"));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" }));
  fireEvent.click((await dialog.findAllByRole("button", { name: "Comentar a linha 1" }))[0]!);
  fireEvent.input(dialog.getByRole("textbox", { name: "Comentário em src/a.ts:1" }), { target: { value: "renomeie isto" } });
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar comentário" }));

  // O turno seguinte desfaz o arquivo inteiro.
  read.mockResolvedValue(review("src/b.ts"));
  for (const next of [{ ...done, status: "running" as const }, done]) {
    vi.mocked(api.task).mockResolvedValue(next);
    await act(async () => {
      socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: next }) });
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
  }
  await waitFor(() => expect(dialog.queryByRole("button", { name: /src\/a\.ts/ })).toBeNull());
  expect(dialog.getByText("renomeie isto")).toBeTruthy();
  expect(dialog.getByText("src/a.ts:1")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Remover o comentário da linha 1" }));
  expect(dialog.queryByText("renomeie isto")).toBeNull();
  expect(dialog.queryByRole("button", { name: /Enviar 1 comentário/ })).toBeNull();
});
