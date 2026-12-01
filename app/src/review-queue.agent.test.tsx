import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task, type WorktreeCheck } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

class FakeSocket {
  static last: FakeSocket | null = null;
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

const now = new Date().toISOString();
const make = (id: string, prompt: string, status: Task["status"], extra: Partial<Task> = {}) =>
  ({ ...taskDefaults, id, prompt, status, agent: "codex", cwd: "/projetos/loja", created_at: now, finished_at: now, session_id: `s-${id}`, summary: null, cost_usd: null, ...extra }) as Task;
const worktree = (id: string) =>
  ({ repo: "/projetos/loja", name: `av-${id}`, path: `/wt/av-${id}`, dir: `/wt/av-${id}`, branch: `av/${id}`, base: "abc", state: "active", commit: null }) as Task["worktree"];

const ready = make("r1", "corrigir o login", "review", { worktree: worktree("r1"), cost_usd: 0.31 });
const conflicted = make("r2", "filtro no quadro", "review", { worktree: worktree("r2") });
const blocked = make("b1", "migrar o esquema", "blocked");
const failed = make("f1", "testes do sandbox", "failed", { summary: "a CLI caiu" });
const check = (task_id: string, extra: Partial<NonNullable<WorktreeCheck["check"]>> = {}): WorktreeCheck => ({
  task_id, repo: "/projetos/loja", error: null,
  check: { paths: ["src/a.ts"], files: 1, additions: 84, deletions: 12, target_branch: "main", conflicts: [], local_changes: [], ...extra },
});

const settings = (extra: object = {}) => localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifyChannel: "app", ...extra }));

let columns: Partial<Record<Task["status"], Task[]>>;

beforeEach(() => {
  settings();
  columns = { review: [ready, conflicted], blocked: [blocked], failed: [failed] };
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.status ? (columns[filter.status] ?? []) : []));
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, review: 2, blocked: 1, failed: 1 });
  vi.spyOn(api, "worktreeChecks").mockResolvedValue([check("r1"), check("r2", { conflicts: ["src/a.ts"] })]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openPanel() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Revisão: 3 tarefas esperando você" }));
  return within(await screen.findByRole("region", { name: "Revisão" }));
}

test("a Revisão separa prontas, com conflito, bloqueadas, falhas e arquivos em disputa", async () => {
  const panel = await openPanel();
  const fix = within(await panel.findByRole("region", { name: /^Ainda não dá para mesclar/ }));
  expect(fix.getByRole("listitem", { name: "filtro no quadro" })).toBeTruthy();
  expect(fix.getByText("Conflito com main")).toBeTruthy();
  expect(fix.queryByRole("button", { name: /Mesclar/ })).toBeNull();

  const list = within(panel.getByRole("region", { name: /^Prontas para revisar/ }));
  const row = within(list.getByRole("listitem", { name: "corrigir o login" }));
  expect(row.getByRole("link").getAttribute("href")).toBe("/tasks/r1");
  expect(row.getByText("+84")).toBeTruthy();
  expect(row.getByText("US$ 0,31")).toBeTruthy();
  expect(list.queryByText("filtro no quadro")).toBeNull();

  expect(within(panel.getByRole("region", { name: /^Bloqueadas/ })).getByText("migrar o esquema")).toBeTruthy();
  expect(within(panel.getByRole("region", { name: /^Falharam/ })).getByText("a CLI caiu")).toBeTruthy();
  const disputed = within(panel.getByRole("region", { name: /^Arquivos mudados por mais de uma tarefa/ }));
  expect(disputed.getByText("src/a.ts")).toBeTruthy();
  expect(disputed.getAllByRole("link")).toHaveLength(2);
  expect(vi.mocked(api.tasks)).toHaveBeenCalledWith(50, undefined, expect.objectContaining({ status: "review", roots: true }));
});

test("mesclar, pedir correção e reenviar só acontecem depois da confirmação", async () => {
  const merge = vi.spyOn(api, "mergeWorktree").mockResolvedValue({ ...ready, status: "completed", worktree: { ...ready.worktree!, state: "merged" } });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...conflicted, status: "queued" });
  const retry = vi.spyOn(api, "retry").mockResolvedValue(make("f2", "testes do sandbox", "queued", { retry_of: "f1" }));
  const panel = await openPanel();
  const confirm = async (name: string) => fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name }));

  fireEvent.click(await panel.findByRole("button", { name: "Pedir correção" }));
  expect(send).not.toHaveBeenCalled();
  await confirm("Enviar");
  await waitFor(() => expect(send).toHaveBeenCalled());
  expect(send.mock.calls[0]![0]).toBe("r2");
  expect(send.mock.calls[0]![1]).toContain("conflito com main");
  expect(send.mock.calls[0]![1]).toContain("- src/a.ts");

  fireEvent.click(panel.getByRole("button", { name: "Mesclar em main" }));
  expect(merge).not.toHaveBeenCalled();
  await confirm("Mesclar");
  await waitFor(() => expect(merge).toHaveBeenCalledWith("r1"));
  // A lista segue o estado que o daemon devolveu.
  await waitFor(() => expect(panel.queryByRole("listitem", { name: "corrigir o login" })).toBeNull());

  fireEvent.click(panel.getByRole("button", { name: "Reenviar" }));
  expect(retry).not.toHaveBeenCalled();
  await confirm("Reenviar");
  await waitFor(() => expect(retry).toHaveBeenCalledWith("f1"));
  // Reenviada, a falha sai da lista.
  await waitFor(() => expect(panel.queryByRole("region", { name: /^Falharam/ })).toBeNull());
});

test("sem a conferência a tarefa segue na lista, mas o merge direto não aparece", async () => {
  vi.mocked(api.worktreeChecks).mockRejectedValue(new Error("caiu"));
  settings({ reviewFailures: "off" });
  const panel = await openPanel();
  expect(await panel.findByText("Não deu para conferir os conflitos das worktrees.")).toBeTruthy();
  expect(panel.getByRole("listitem", { name: "corrigir o login" })).toBeTruthy();
  expect(panel.queryByRole("button", { name: /Mesclar/ })).toBeNull();
  expect(panel.queryByRole("region", { name: /^Falharam/ })).toBeNull();
  expect(panel.getByRole("button", { name: "Ver o diff de corrigir o login" })).toBeTruthy();
});
