import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Project } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

function setup(project: Project) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, agent: "claude_code" }));
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("padrões do projeto são salvos na visão do projeto", async () => {
  const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
  setup(project);
  const update = vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
  await screen.findByRole("heading", { name: "Padrões ao delegar" });
  {
    const result = await agent.act({
      steps: [
        { ref: "Agent", action: "setValue", args: ["codex"] },
        { ref: "Autonomia", action: "setValue", args: ["read_only"] },
        { ref: "Isolar numa worktree", action: "setValue", args: ["yes"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(screen.getByRole("button", { name: "Salvar padrões" }));
  await waitFor(() =>
    expect(update).toHaveBeenCalledWith("p1", { defaults: { agent: "codex", autonomy: "read_only", isolated: true } }),
  );
});

test("com mais de uma conta do Claude Code, o projeto guarda a dele", async () => {
  const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
  setup(project);
  vi.mocked(api.agents).mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true, accounts: [{ name: "claude" }, { name: "claude-work", label: "work" }] },
  ]);
  const update = vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
  const section = await screen.findByRole("region", { name: "Padrões ao delegar" });
  await within(section).findByRole("combobox", { name: "Conta do Claude Code" });
  const result = await agent.act({ steps: [{ ref: "Padrões ao delegar > Conta do Claude Code", action: "setValue", args: ["claude-work"] }] });
  expect(result.ok, result.error?.message).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Salvar padrões" }));
  await waitFor(() => expect(update).toHaveBeenCalledWith("p1", { defaults: { account: "claude-work" } }));
});

test("o Delegar usa os padrões do projeto escolhido", async () => {
  setup({
    id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z",
    defaults: { agent: "codex", autonomy: "read_only" },
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await waitFor(() => expect(dialog.getByRole("radio", { name: /Codex/ }).getAttribute("aria-checked")).toBe("true"));
  expect(dialog.getByRole("radio", { name: "Somente leitura" }).getAttribute("aria-checked")).toBe("true");
});
