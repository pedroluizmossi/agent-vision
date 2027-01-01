import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project, type Task, type TaskPull, type TaskWorktree } from "@/api";
import { keys, queryClient } from "@/lib/daemon/cache";
import { providerOf } from "@/lib/providers";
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

test("os detalhes dizem o que ficou fora do pull request mesclado", async () => {
  const delivery = { pull: { number: 7, url: pull.url }, commits: 1, files: 0, head: "def", turns: 1, at: "2026-12-14T00:05:00Z" };
  renderApp({ ...task, pull: { ...pull, state: "merged", linked: true }, worktree: { ...worktree, delivery } });
  expect(await screen.findByText("O PR #7 foi mesclado, mas a worktree tem 1 commit fora dele.")).toBeTruthy();
  expect(screen.queryByText(/escarte a worktree/)).toBeNull();
});

test("a tarefa entregue diz só que se encerra sozinha", async () => {
  const delivery = { pull: { number: 7, url: pull.url }, commits: 0, files: 0, head: "def", turns: 1, at: "2026-12-14T00:05:00Z" };
  renderApp({ ...task, pull: { ...pull, state: "merged", linked: true }, worktree: { ...worktree, delivery } });
  expect(await screen.findByText("O PR #7 foi mesclado. A tarefa se encerra um dia depois; uma mensagem nova adia.")).toBeTruthy();
  expect(screen.queryByText(/escarte a worktree/)).toBeNull();
});

test("o PR vinculado e mesclado não diz que descartar é o único jeito de encerrar", async () => {
  renderApp({ ...task, pull: { ...pull, state: "merged", linked: true } });
  expect(await screen.findByText("Mesclado. Para encerrar a tarefa já, descarte a worktree.")).toBeTruthy();
});

test("tarefa em revisão abre o pull request pelo painel de detalhes", async () => {
  const publish = vi.spyOn(api, "publishTaskPull").mockRejectedValueOnce(new Error("offline")).mockResolvedValue({ ...task, pull });
  vi.spyOn(api, "taskPullDraft").mockResolvedValue({ number: null, title: "feat: troca o título", body: "## Resumo\n\nFeito.", template: true, suggested: null });
  renderApp(task);
  await screen.findByRole("heading", { name: "troque o título" });
  expect(screen.queryByRole("region", { name: "Pull request" })).toBeNull();

  fireEvent.click(await screen.findByRole("button", { name: "Abrir pull request" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Abrir pull request" }));
  const title = await dialog.findByLabelText<HTMLInputElement>("Título");
  const body = dialog.getByLabelText<HTMLTextAreaElement>("Descrição (Markdown)");
  expect([title.value, body.value]).toEqual(["feat: troca o título", "## Resumo\n\nFeito."]);
  expect(dialog.getByText(/modelo do repositório/)).toBeTruthy();
  expect(publish).not.toHaveBeenCalled();
  const submit = dialog.getByRole<HTMLButtonElement>("button", { name: "Abrir pull request" });
  fireEvent.input(title, { target: { value: " " } });
  expect(submit.disabled).toBe(true);
  fireEvent.input(title, { target: { value: "feat(app): troca o título" } });
  fireEvent.input(body, { target: { value: "" } });
  fireEvent.click(submit);
  // O que falha não apaga o que foi escrito.
  expect((await dialog.findByRole("alert")).textContent).toContain("offline");
  expect(title.value).toBe("feat(app): troca o título");
  fireEvent.click(submit);
  await waitFor(() => expect(publish).toHaveBeenCalledTimes(2));
  expect(publish).toHaveBeenLastCalledWith(task.id, { title: "feat(app): troca o título", body: "" });
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  expect(card.getByRole("button", { name: "#7 dono/app" })).toBeTruthy();
  expect(card.getByText("aberto")).toBeTruthy();
  expect(card.getByText("CI ainda não consultado")).toBeTruthy();
  // Com o PR aberto, o mesmo botão passa a atualizar; sem falha, não há o que mandar ao agent.
  expect(card.getByRole("button", { name: "Atualizar pull request" })).toBeTruthy();
  expect(card.queryByRole("button", { name: "Enviar falhas do CI ao agent" })).toBeNull();
});

test("CI com falha mostra os checks e manda as falhas ao agent", async () => {
  const failing: Task = { ...task, pull: { ...pull, title: "Troca o título", size: { additions: 12, deletions: 3, files: 2 },
    standing: { draft: false, merge: "conflict", review: "changes_requested" }, checked_at: "2026-12-14T00:05:00Z",
    checks: { passed: 2, failed: 1, pending: 0, failing: [{ name: "CI / test", url: "https://github.com/dono/app/actions/runs/1" }] } } };
  const fix = vi.spyOn(api, "fixTaskPull").mockResolvedValue({ ...failing, status: "running", turns: 2 });
  renderApp(failing);
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  // O mesmo resumo da lista de PRs da conversa.
  const summary = card.getByRole("button", { name: "#7 Troca o título" }).nextElementSibling!;
  expect(summary.textContent).toMatch(/^aberto · conflito com a branch de destino · CI falhou · mudanças pedidasapp · \+12 −3 em 2 arquivos · consultado /);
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
  await waitFor(() => expect(publish).toHaveBeenLastCalledWith(open.id, { rebuild: true }));
});

test("editar o texto de um PR aberto parte do que está no serviço e manda só o que mudou", async () => {
  const open: Task = { ...task, pull };
  const draft = vi.spyOn(api, "taskPullDraft").mockResolvedValue({ number: 7, title: "feat: a", body: "de @ana", template: false, suggested: "## Resultado\n\nFeito." });
  const edit = vi.spyOn(api, "editTaskPull").mockRejectedValueOnce(new ApiError("mudou no GitHub", 409, "conflict")).mockResolvedValue(open);
  const publish = vi.spyOn(api, "publishTaskPull");
  renderApp(open);
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  fireEvent.click(card.getByRole("button", { name: "Editar título e descrição" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Editar título e descrição" }));
  const save = await dialog.findByRole<HTMLButtonElement>("button", { name: "Salvar" });
  expect(save.disabled).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Usar o resultado atual da tarefa" }));
  fireEvent.click(save);
  expect(await dialog.findByText(/mudou no GitHub/)).toBeTruthy();
  expect(edit).toHaveBeenCalledWith(open.id, { body: "## Resultado\n\nFeito.", seen: { title: "feat: a", body: "de @ana" } });

  // Outra pessoa editou: recarregar traz o texto dela, e a edição recomeça dali.
  draft.mockResolvedValue({ number: 7, title: "feat: b", body: "dela", template: false, suggested: null });
  fireEvent.click(dialog.getByRole("button", { name: "Descartar minha edição e carregar o texto atual" }));
  await waitFor(() => expect(dialog.getByLabelText<HTMLInputElement>("Título").value).toBe("feat: b"));
  fireEvent.input(dialog.getByLabelText("Título"), { target: { value: "feat: c" } });
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(edit).toHaveBeenLastCalledWith(open.id, { title: "feat: c", seen: { title: "feat: b", body: "dela" } }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(publish).not.toHaveBeenCalled();
});

test("provedor que não edita o texto não oferece a ação", async () => {
  const plain = { ...providerOf("github")!, id: "gitlab", pulls: { edit_text: false, templates: [] } };
  queryClient.setQueryData(keys.providers, [plain]);
  renderApp({ ...task, pull: { ...pull, provider: "gitlab" } });
  const card = within(await screen.findByRole("region", { name: "Pull request" }));
  expect(card.getByRole("button", { name: "Atualizar pull request" })).toBeTruthy();
  expect(card.queryByRole("button", { name: "Editar título e descrição" })).toBeNull();
  queryClient.removeQueries({ queryKey: keys.providers });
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
