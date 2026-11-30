import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskSpecInput } from "@/api";
import { createAppRouter } from "@/router";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("comparar agents manda o mesmo pedido isolado para cada CLI e abre a comparação", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: "/projetos/meu app", branch: "main", head: { id: "abc", summary: "x", author: "a", time: 0 } as never, upstream: null,
    ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0,
  });
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "taskReview").mockResolvedValue({ files: [], omitted: 0, additions: 0, deletions: 0, target_branch: "main" });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: null, available: false },
  ]);
  let n = 0;
  const submit = vi.spyOn(api, "submit").mockImplementation(async (spec: TaskSpecInput) => ({
    ...spec, id: `${++n}0000000-2222-3333-4444-555555555555`, status: "queued", created_at: "2026-11-24T00:00:00Z",
    started_at: null, finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
  }) as Task);
  vi.spyOn(api, "task").mockImplementation(async (id) => ({ ...(submit.mock.results[Number(id[0]) - 1]?.value as unknown as Task) }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, agent: "claude_code" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  const codex = await dialog.findByRole("checkbox", { name: "Codex" });
  expect(dialog.queryByRole("checkbox", { name: "Oh My Pi" })).toBeNull();
  fireEvent.click(codex);
  expect(dialog.getByText(/Todos rodam isolados em worktrees/)).toBeTruthy();
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["trocar o hash de senha"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(2));
  expect(submit.mock.calls[0][0]).toMatchObject({ agent: "claude_code", isolated: true, prompt: "trocar o hash de senha" });
  expect(submit.mock.calls[1][0]).toMatchObject({ agent: "codex", isolated: true, prompt: "trocar o hash de senha" });
  await waitFor(() => expect(router.state.location.pathname).toBe("/compare"));
  expect(router.state.location.search).toEqual({ ids: "10000000-2222-3333-4444-555555555555,20000000-2222-3333-4444-555555555555" });
});
