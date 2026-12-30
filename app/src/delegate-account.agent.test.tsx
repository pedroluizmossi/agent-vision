import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type AccountInfo, type AgentInfo, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "revisar o PR", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "full", status: "queued", created_at: new Date().toISOString(), started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};

async function openDelegate(agents: AgentInfo[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["revisar o PR"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  return { dialog, submit };
}

const claude = (accounts?: AccountInfo[]): AgentInfo => ({ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true, accounts });

test("com duas contas do Claude Code, o delegar escolhe a conta da tarefa", async () => {
  // A conta com apelido aparece pelo apelido; o envio leva o nome da pasta.
  const { dialog, submit } = await openDelegate([claude([{ name: "claude" }, { name: "claude-work", label: "Trabalho" }])]);
  const picker = await dialog.findByRole("combobox", { name: "Conta do Claude Code" });
  await waitFor(() => expect(picker.textContent).toBe("claude"));
  const picked = await agent.act({ steps: [{ ref: "Delegar tarefa > Conta do Claude Code", action: "setValue", args: ["claude-work"] }] });
  expect(picked.ok, picked.error?.message).toBe(true);
  expect(picker.textContent).toBe("Trabalho");
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ account: "claude-work" });
});

test("com uma conta só, o delegar não mostra o seletor nem manda a conta", async () => {
  const { dialog, submit } = await openDelegate([claude([{ name: "claude" }])]);
  expect(dialog.queryByRole("combobox", { name: "Conta do Claude Code" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).not.toHaveProperty("account");
});

test("sem escolha no Delegar, a conta dos padrões aparece, e o envio a deixa com o daemon", async () => {
  await api.saveRunDefaults({ agent: null, models: {}, account: "claude-work" });
  const { dialog, submit } = await openDelegate([claude([{ name: "claude" }, { name: "claude-work", label: "Trabalho" }])]);
  await waitFor(() => expect(dialog.getByRole("combobox", { name: "Conta do Claude Code" }).textContent).toBe("Trabalho"));
  expect(dialog.getByText("A sua conta padrão (Configurações → CLIs → Claude Code).")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).not.toHaveProperty("account");
});
