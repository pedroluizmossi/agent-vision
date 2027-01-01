import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type GitInfo, type Project, type SystemInfo, type Task, type TaskWorktree } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const ID = "11111111-2222-3333-4444-555555555555";
const task: Task = { ...taskDefaults,
  id: ID, agent: "claude_code", prompt: "refino geral", cwd: "/dev/loja", autonomy: "full", status: "running",
  created_at: ts, started_at: ts, finished_at: null, exit_code: null, session_id: "s1", cost_usd: null, summary: null, retry_of: null, turns: 1,
};
const away = { dir: "/dev/loja/.claude/worktrees/refino-geral", branch: "fix/refino-geral" };
const project = { id: "p1", name: "loja", path: "/dev/loja", created_at: ts } as Project;

let current: Task;
let sockets: { onmessage?: (m: { data: string }) => void }[] = [];
const update = (next: Task) => {
  current = next;
  act(() => sockets.forEach((ws) => ws.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: next }) })));
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  sockets = [];
  current = task;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (m: { data: string }) => void;
    constructor() { sockets.push(this); queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue({ branch: "chore/antiga", ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0 } as unknown as GitInfo);
  vi.spyOn(api, "approvals").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
  vi.spyOn(api, "tasks").mockImplementation(async () => [current]);
  vi.spyOn(api, "task").mockImplementation(async () => current);
  vi.spyOn(api, "taskTree").mockImplementation(async () => [current]);
  vi.spyOn(api, "events").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

async function open() {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${ID}`] }))} />
    </QueryClientProvider>,
  );
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
  const details = screen.queryByRole("complementary", { name: "Detalhes da conversa" })
    ?? (fireEvent.click(screen.getByRole("button", { name: "Mostrar detalhes" })), await screen.findByRole("complementary", { name: "Detalhes da conversa" }));
  const value = (label: string) => within(details).queryByText(label, { selector: "dt" })?.parentElement!.querySelector("dd")!.textContent;
  await waitFor(() => expect(value("Diretório")).toBeTruthy());
  // O rodapé do campo: a pasta e a branch, cada uma com a dica dela.
  const footer = (dir: string, branch: string) =>
    !!document.querySelector(`[title="Branch: ${branch}"]`)?.parentElement!.querySelector(`[title="${dir}"]`);
  return { value, footer };
}

test("a pasta e a branch seguem o agent quando ele entra numa worktree e quando sai, sem recarregar", async () => {
  const { value, footer } = await open();
  await waitFor(() => expect(value("Branch")).toBe("chore/antiga"));
  expect(value("Diretório")).toBe("loja");
  expect(footer("/dev/loja", "chore/antiga")).toBe(true);

  update({ ...task, agent_folder: away });
  await waitFor(() => expect(value("Branch")).toBe("fix/refino-geral"));
  expect(value("Diretório")).toBe("refino-geral");
  expect(footer(away.dir, "fix/refino-geral")).toBe(true);
  expect(document.querySelector('[title="Branch: chore/antiga"]')).toBeNull();

  update(task);
  await waitFor(() => expect(value("Branch")).toBe("chore/antiga"));
  expect(value("Diretório")).toBe("loja");
  expect(footer("/dev/loja", "chore/antiga")).toBe(true);
});

test("a worktree do agent vale ao abrir o app e não ganha Mesclar nem Descartar", async () => {
  current = { ...task, status: "completed", finished_at: ts, agent_folder: away };
  const { value } = await open();
  expect(value("Diretório")).toBe("refino-geral");
  expect(value("Branch")).toBe("fix/refino-geral");
  expect(screen.queryByRole("button", { name: /Mesclar|Descartar/ })).toBeNull();
});

test("com o HEAD destacado, a branch da pasta antiga não aparece no lugar", async () => {
  current = { ...task, agent_folder: { dir: away.dir } };
  const { value } = await open();
  expect(value("Diretório")).toBe("refino-geral");
  await waitFor(() => expect(api.projectGit).toHaveBeenCalled());
  expect(value("Branch")).toBeUndefined();
  expect(document.querySelector('[title^="Branch:"]')).toBeNull();
});

test("a tarefa isolada que não sai da worktree dela continua como antes", async () => {
  const worktree = { state: "active", branch: "av/refino", dir: "/dados/worktrees/av-1", path: "/dados/worktrees/av-1", repo: "/dev/loja", base: "master" } as unknown as TaskWorktree;
  current = { ...task, worktree };
  const { value, footer } = await open();
  expect(value("Diretório")).toBe("loja");
  expect(footer("/dev/loja", "av/refino")).toBe(true);
});
