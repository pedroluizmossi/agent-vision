import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Preset } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const reviewer: Preset = {
  id: "rev", name: "Revisor", description: "revisa diffs", agent: "claude_code", model: null, effort: null, autonomy: "read_only",
  isolated: false, instructions: "", delegates_to: [], max_cost_usd: null, code_index: false,
  created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openPresets(preset: Preset, plugins: string[] = [], native = false) {
  vi.spyOn(api, "health").mockResolvedValue({ native_integrations: native } as Awaited<ReturnType<typeof api.health>>);
  vi.spyOn(api, "plugins").mockResolvedValue(plugins.map((id) => ({
    id, status: "enabled", manifest: { name: id, contributes: { tools: true } },
  })) as Awaited<ReturnType<typeof api.plugins>>);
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

test("no Windows o preset liga a consulta ao ai-memory e salva o campo", async () => {
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  const dialog = await openPresets(reviewer, [], true);

  // Preset antigo, sem o campo: começa desligado.
  const toggle = await dialog.findByRole("switch", { name: "Consulta o ai-memory" });
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  expect(dialog.getByText(/sempre no projeto da tarefa/)).toBeTruthy();
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("true"));

  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
  expect(update.mock.calls[0][1]).toMatchObject({ name: "Revisor", ai_memory: true });
});

test("no Oh My Pi o aviso diz que as ferramentas chegam por av_call", async () => {
  const dialog = await openPresets({ ...reviewer, agent: "omp", ai_memory: true }, ["ai-memory"]);
  expect(await dialog.findByText(/No Oh My Pi, as ferramentas de plugin chegam por av_tools e av_call/)).toBeTruthy();
});

test("sem plugins não há controles de memória nem de índice no Linux", async () => {
  const dialog = await openPresets({ ...reviewer, ai_memory: true, code_index: true });
  await dialog.findByRole("button", { name: "Salvar preset" });
  expect(dialog.queryByText(/Consulta o (ai-memory|code-index)/)).toBeNull();
  expect(dialog.queryByRole("checkbox", { name: /ai-memory|code-index/ })).toBeNull();
});

test("a seleção de plugins substitui o acesso antigo sem duplicar ferramentas", async () => {
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  const dialog = await openPresets({ ...reviewer, ai_memory: true }, ["ai-memory", "code-index"]);
  const memory = await dialog.findByRole("checkbox", { name: /ai-memory/ });
  expect(memory.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(memory);
  fireEvent.click(dialog.getByRole("checkbox", { name: /code-index/ }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
  expect(update.mock.calls[0][1]).toMatchObject({ ai_memory: false, plugin_tools: ["code-index"] });
});
