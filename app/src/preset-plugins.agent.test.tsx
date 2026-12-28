import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type PluginInfo, type Preset } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const reviewer: Preset = {
  id: "rev", name: "Revisor", description: "", agent: "claude_code", model: null, effort: null, autonomy: "read_only",
  isolated: false, instructions: "", delegates_to: [], mcp_servers: [],
  plugin_tools: ["antigo"],
  created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};

const plugin = (id: string, name: string, status: PluginInfo["status"], tools: boolean): PluginInfo => ({
  id,
  status,
  dir: `/plugins/${id}`,
  manifest: {
    id, name, version: "1", api: 1, command: ["bin/plugin"],
    contributes: { events: false, tools },
    permissions: { network: false, scopes: [], max_autonomy: null },
  } as PluginInfo["manifest"],
  has_settings: false,
  enabled: status === "enabled",
  changes: [],
  runtime: "not_started",
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openPresets(preset: Preset, plugins: PluginInfo[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([preset]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "presetUsage").mockResolvedValue([]);
  vi.spyOn(api, "plugins").mockResolvedValue(plugins);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  // Os agents são uma tela da área de bots (`#/agents`), não mais um diálogo do cabeçalho.
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([]);
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/agents"] }))} /></QueryClientProvider>);
  await screen.findByRole("heading", { level: 1, name: "Agents" });
  return within(document.body);
}

test("no Oh My Pi o aviso diz que as ferramentas chegam por av_call", async () => {
  const dialog = await openPresets({ ...reviewer, agent: "omp" }, [plugin("ai-memory", "ai-memory", "enabled", true)]);
  expect(await dialog.findByText(/No Oh My Pi, as ferramentas de plugin chegam por av_tools e av_call/)).toBeTruthy();
});

test("o preset escolhe os plugins ligados que oferecem ferramentas", async () => {
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  const dialog = await openPresets(reviewer, [
    plugin("jira", "Jira", "enabled", true),
    plugin("so-eventos", "Só eventos", "enabled", false),
    plugin("desligado", "Desligado", "disabled", true),
  ]);
  const section = within(await dialog.findByRole("group", { name: "Ferramentas de plugins" }));
  // Só o ligado com ferramentas, mais o já escolhido que saiu da lista (com aviso, para tirar).
  const jira = await section.findByRole("checkbox", { name: /Jira/ });
  expect(section.getAllByRole("checkbox")).toHaveLength(2);
  expect(section.queryByText("Só eventos")).toBeNull();
  expect(section.queryByText("desligado")).toBeNull();
  const antigo = section.getByRole("checkbox", { name: /antigo/ });
  expect(antigo.getAttribute("aria-checked")).toBe("true");
  expect(section.getByText(/as tarefas não vão receber estas ferramentas/)).toBeTruthy();

  fireEvent.click(jira);
  fireEvent.click(antigo);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][1].plugin_tools).toEqual(["jira"]);
});
