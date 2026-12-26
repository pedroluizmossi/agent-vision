import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project, type Task, type TaskPull, type TaskWorktree } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const worktree: TaskWorktree = {
  repo: "/home/dev/projeto", name: "av-11111111", path: "/dados/worktrees/av-11111111", dir: "/dados/worktrees/av-11111111",
  branch: "av/11111111", base: "abc", commit: null, state: "active",
};

const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "troque o título", cwd: "/home/dev/projeto",
  role: "implementador", model: null, autonomy: "full", isolated: true, status: "review",
  created_at: "2026-12-14T00:00:00Z", started_at: "2026-12-14T00:00:00Z", finished_at: "2026-12-14T00:00:05Z",
  exit_code: 0, session_id: "s1", cost_usd: null, summary: "Feito.", retry_of: null, turns: 1, worktree,
};

const pull: TaskPull = {
  url: "https://github.com/dono/app/pull/7", number: 7, provider: "github", host: "github.com", owner: "dono", repo: "app", branch: "av/troque-o-titulo-11111111",
  commit: "a".repeat(40), state: "open", published_at: "2026-12-14T00:01:00Z",
};

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-12-14T00:00:00Z" };

class FakeSocket {
  onopen: (() => void) | null = null;
  constructor() { queueMicrotask(() => this.onopen?.()); }
  close() {}
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskPullCandidates").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(shown: Task) {
  vi.spyOn(api, "tasks").mockResolvedValue([shown]);
  vi.spyOn(api, "task").mockResolvedValue(shown);
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${shown.id}`] }));
  render(<QueryClientProvider client={queryClient}><RouterProvider router={router} /></QueryClientProvider>);
}

test("tarefa em revisão abre o pull request pelo painel de detalhes", async () => {
  const publish = vi.spyOn(api, "publishTaskPull").mockResolvedValue({ ...task, pull });
  renderApp(task);
  await screen.findByRole("heading", { name: "troque o título" });
  expect(screen.queryByRole("region", { name: "Pull request" })).toBeNull();

  fireEvent.click(await screen.findByRole("button", { name: "Abrir pull request" }));
  await waitFor(() => expect(publish).toHaveBeenCalledWith(task.id));
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  expect(card.getByText("dono/app #7")).toBeTruthy();
  expect(card.getByText("aberto")).toBeTruthy();
  expect(card.getByText("CI ainda não consultado")).toBeTruthy();
  // Com o PR aberto, o mesmo botão passa a atualizar; sem falha, não há o que mandar ao agent.
  expect(card.getByRole("button", { name: "Atualizar pull request" })).toBeTruthy();
  expect(card.queryByRole("button", { name: "Enviar falhas do CI ao agent" })).toBeNull();
});

test("CI com falha mostra os checks e manda as falhas ao agent", async () => {
  const failing: Task = { ...task, pull: { ...pull, checked_at: "2026-12-14T00:05:00Z",
    checks: { passed: 2, failed: 1, pending: 0, failing: [{ name: "CI / test", url: "https://github.com/dono/app/actions/runs/1" }] } } };
  const fix = vi.spyOn(api, "fixTaskPull").mockResolvedValue({ ...failing, status: "running", turns: 2 });
  renderApp(failing);
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  expect(card.getByText(/1 check falhou · 2 passaram/)).toBeTruthy();
  expect(within(card.getByRole("list", { name: "Checks que falharam" })).getByRole("button", { name: "CI / test" })).toBeTruthy();

  fireEvent.click(card.getByRole("button", { name: "Enviar falhas do CI ao agent" }));
  await waitFor(() => expect(fix).toHaveBeenCalledWith(task.id));
});

test("pull request mesclado pede para descartar a worktree e não oferece publicar", async () => {
  renderApp({ ...task, pull: { ...pull, state: "merged" } });
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  expect(card.getByText("mesclado")).toBeTruthy();
  expect(card.getByText("Mesclado. Descarte a worktree para encerrar a tarefa.")).toBeTruthy();
  expect(card.queryByRole("button", { name: /pull request$/ })).toBeNull();
});

test("commit de fora no branch pede confirmação antes de refazer", async () => {
  const open: Task = { ...task, pull };
  const publish = vi.spyOn(api, "publishTaskPull")
    .mockRejectedValueOnce(new ApiError("o branch av/x de dono/app tem commits que não saíram daqui (@ccccccc).", 409, "publish_warn"))
    .mockResolvedValueOnce({ ...open, pull: { ...pull, commit: "d".repeat(40) } });
  renderApp(open);
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  fireEvent.click(card.getByRole("button", { name: "Atualizar pull request" }));

  const dialog = within(await screen.findByRole("alertdialog", { name: "Refazer o branch do pull request?" }));
  expect(dialog.getByText(/commits que não saíram daqui/)).toBeTruthy();
  expect(publish).toHaveBeenCalledTimes(1);
  fireEvent.click(dialog.getByRole("button", { name: "Refazer o branch" }));
  await waitFor(() => expect(publish).toHaveBeenLastCalledWith(open.id, true));
});

test("oferece vincular o PR da worktree em vez de publicar outra vez", async () => {
  vi.mocked(api.taskPullCandidates).mockResolvedValue([pull]);
  const link = vi.spyOn(api, "linkTaskPull").mockResolvedValue({ ...task, pull });
  const publish = vi.spyOn(api, "publishTaskPull");
  renderApp(task);
  const attach = await screen.findByRole("button", { name: "Vincular #7" });
  expect(screen.queryByRole("button", { name: "Abrir pull request" })).toBeNull();
  fireEvent.click(attach);
  await screen.findByRole("button", { name: "Atualizar pull request" });
  expect(link).toHaveBeenCalledWith(task.id, pull.url);
  expect(publish).not.toHaveBeenCalled();
});

test("o vínculo manual substitui um PR fechado pela URL de outro aberto", async () => {
  const link = vi.spyOn(api, "linkTaskPull").mockResolvedValue({ ...task, pull });
  renderApp({ ...task, pull: { ...pull, number: 8, state: "closed" } });
  fireEvent.click(await screen.findByRole("button", { name: "Vincular um pull request existente" }));
  fireEvent.change(screen.getByLabelText("Número ou URL do PR"), { target: { value: pull.url } });
  fireEvent.click(screen.getByRole("button", { name: "Vincular pull request" }));
  await screen.findByRole("button", { name: "Atualizar pull request" });
  expect(link).toHaveBeenCalledWith(task.id, pull.url);
});

test("falha de consulta não vira lista vazia e permite tentar de novo", async () => {
  vi.mocked(api.taskPullCandidates).mockRejectedValueOnce(new Error("offline"));
  renderApp(task);
  const retry = await screen.findByRole("button", { name: "Tentar novamente" });
  expect(screen.queryByRole("button", { name: "Abrir pull request" })).toBeNull();
  fireEvent.click(retry);
  await screen.findByRole("button", { name: "Abrir pull request" });
});
