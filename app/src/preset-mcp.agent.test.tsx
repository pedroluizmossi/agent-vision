import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Preset } from "@/api";
import { createAppRouter } from "@/router";
import { mcpServerProblem } from "@/components/PresetsDialog";

const reviewer: Preset = {
  id: "rev", name: "Revisor", description: "revisa diffs", agent: "claude_code", model: null, effort: null, autonomy: "read_only",
  isolated: false, instructions: "", delegates_to: [], max_cost_usd: null, code_index: false,
  mcp_servers: [{ name: "docs", url: "http://127.0.0.1:9000/mcp", token_env: null }],
  created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("as regras dos servidores MCP são as do daemon", () => {
  const ok = { name: "jira", url: "https://mcp.exemplo.com/mcp/", token_env: "JIRA_TOKEN" };
  expect(mcpServerProblem(ok, [ok], 0)).toBeNull();
  expect(mcpServerProblem({ ...ok, url: "http://[::1]:8080" }, [], 0)).toBeNull();
  expect(mcpServerProblem({ ...ok, name: "a__b" }, [], 0)).toBe("name");
  expect(mcpServerProblem({ ...ok, name: "agent_vision" }, [], 0)).toBe("reserved");
  expect(mcpServerProblem(ok, [ok, ok], 1)).toBe("duplicate");
  for (const url of ["http://exemplo.com", "http://127.evil.com", "https://u@x.com", "https://x.com/?t=1", "ftp://x"]) {
    expect(mcpServerProblem({ ...ok, url }, [], 0)).toBe("url");
  }
  expect(mcpServerProblem({ ...ok, token_env: "jira" }, [], 0)).toBe("token");
});

test("o preset ganha, valida e remove servidores MCP", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([reviewer]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "presetUsage").mockResolvedValue([]);
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const open = await screen.findByRole("button", { name: "Presets de agent" });
  await waitFor(() => expect(open).toHaveProperty("disabled", false));
  fireEvent.click(open);
  const dialog = within(await screen.findByRole("dialog", { name: "Presets de agent" }));
  const first = within(await dialog.findByRole("group", { name: "Servidor 1" }));
  expect(first.getByRole<HTMLInputElement>("textbox", { name: "Nome" }).value).toBe("docs");

  fireEvent.click(dialog.getByRole("button", { name: "Adicionar servidor" }));
  const second = within(await dialog.findByRole("group", { name: "Servidor 2" }));
  const save = dialog.getByRole("button", { name: "Salvar preset" });
  fireEvent.input(second.getByRole("textbox", { name: "Nome" }), { target: { value: "Jira" } });
  expect((await second.findByRole("alert")).textContent).toContain("letras minúsculas");
  expect(save).toHaveProperty("disabled", true);
  fireEvent.input(second.getByRole("textbox", { name: "Nome" }), { target: { value: "jira" } });
  fireEvent.input(second.getByRole("textbox", { name: "URL" }), { target: { value: "http://mcp.exemplo.com" } });
  await waitFor(() => expect(second.getByRole("alert").textContent).toContain("https://"));
  fireEvent.input(second.getByRole("textbox", { name: "URL" }), { target: { value: " https://mcp.exemplo.com/mcp " } });
  fireEvent.input(second.getByRole("textbox", { name: "Variável do token" }), { target: { value: "JIRA_TOKEN" } });
  await waitFor(() => expect(second.queryByRole("alert")).toBeNull());

  // Remover o primeiro deixa só o novo, que é salvo aparado e com o nome da variável.
  fireEvent.click(first.getByRole("button", { name: "Remover o servidor docs" }));
  await waitFor(() => expect(dialog.queryByRole("group", { name: "Servidor 2" })).toBeNull());
  await waitFor(() => expect(save).toHaveProperty("disabled", false));
  fireEvent.click(save);
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][1].mcp_servers).toEqual([
    { name: "jira", url: "https://mcp.exemplo.com/mcp", token_env: "JIRA_TOKEN" },
  ]);
});
