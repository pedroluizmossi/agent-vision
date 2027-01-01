// Onde a conversa nova trabalha: na pasta ou numa worktree, e de qual branch ela parte.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type GitInfo, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = "2026-12-20T00:00:00Z";
const project: Project = { id: "p1", name: "app", path: "/dev/app", created_at: ts };
const git: GitInfo = {
  root: "/dev/app", branch: "main", head: { id: "abc", short_id: "abc", summary: "um", author: "Ana", time: ts },
  upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0,
};
const chat: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "oi", cwd: "/dev/app", role: null, model: null,
  autonomy: "full", status: "completed", chat: true, created_at: ts, started_at: ts, finished_at: ts, exit_code: 0,
  session_id: "s1", cost_usd: null, summary: "feito", retry_of: null, turns: 1,
};

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(git);
  vi.spyOn(api, "projectBranches").mockResolvedValue([
    { name: "main", remote: false, time: ts }, { name: "versao/2", remote: false, time: ts }, { name: "origin/outra", remote: true, time: ts },
  ]);
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: [], truncated: false });
  vi.spyOn(api, "workspaces").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
});
afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

function setup() {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/chat"] }))} /></QueryClientProvider>);
  return submit;
}
const send = async () => {
  fireEvent.input(await screen.findByRole("textbox", { name: "Mensagem" }), { target: { value: "arrume o login" } });
  const button = screen.getByRole("button", { name: "Enviar" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
};
const place = () => screen.findByRole("combobox", { name: "Onde o agent trabalha" });

test("mostra a branch da pasta e, sem isolar, o pedido é o de antes", async () => {
  const submit = setup();
  expect((await place()).textContent).toContain("Na pasta · main");
  expect(screen.queryByRole("button", { name: /Branch de partida/ })).toBeNull();
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0]![0]).not.toHaveProperty("isolated");
});

test("isola a conversa numa worktree que parte da branch escolhida", async () => {
  const submit = setup();
  fireEvent.click(await place());
  fireEvent.click(await screen.findByRole("option", { name: /^Worktree isolada/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Branch de partida: main" }));
  fireEvent.click(await screen.findByRole("option", { name: /versao\/2/ }));
  await screen.findByRole("button", { name: "Branch de partida: versao/2" });
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ chat: true, isolated: true, base_branch: "versao/2" })));
});

test("começa isolada pelo padrão do projeto, que vale mais que a preferência", async () => {
  vi.mocked(api.projects).mockResolvedValue([{ ...project, defaults: { isolated: true } }]);
  const submit = setup();
  await waitFor(async () => expect((await place()).textContent).toContain("Worktree isolada"));
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ isolated: true })));
  expect(submit.mock.calls[0]![0]).not.toHaveProperty("base_branch");
});

test("avisa da pasta ocupada por outra conversa e isola dali", async () => {
  vi.mocked(api.tasks).mockResolvedValue([{ ...chat, status: "running", finished_at: null }]);
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Isolar" }));
  expect((await place()).textContent).toContain("Worktree isolada");
  expect(screen.queryByText(/Outra tarefa já escreve nesta pasta/)).toBeNull();
});

test("fora de um repositório não há o que escolher", async () => {
  vi.mocked(api.projectGit).mockResolvedValue(null);
  setup();
  await screen.findByRole("combobox", { name: "Onde o chat roda" });
  await waitFor(() => expect(api.projectGit).toHaveBeenCalled());
  expect(screen.queryByRole("combobox", { name: "Onde o agent trabalha" })).toBeNull();
});
