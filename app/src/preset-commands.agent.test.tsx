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

async function openPresets(preset: Preset) {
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

test("liberar um comando num preset só leitura sobe para Pode editar e salva a lista", async () => {
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  const dialog = await openPresets(reviewer);

  expect(await dialog.findByText(/O que fica fora da lista é negado/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("checkbox", { name: "gh" }));
  expect(await dialog.findByText(/A autonomia ficou Pode editar/)).toBeTruthy();

  // Só o nome do programa: com argumento, o campo recusa.
  const custom = dialog.getByRole("textbox", { name: "Outro comando" });
  fireEvent.input(custom, { target: { value: "gh pr" } });
  expect(await dialog.findByText(/Só o nome do programa/)).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Adicionar" })).toHaveProperty("disabled", true);
  fireEvent.input(custom, { target: { value: "terraform" } });
  fireEvent.keyDown(custom, { key: "Enter" });
  expect(await dialog.findByRole("checkbox", { name: "terraform" })).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
  expect(update.mock.calls[0][1]).toMatchObject({ autonomy: "edit", commands: ["gh", "terraform"] });
});

test("qualquer comando libera o terminal inteiro", async () => {
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  const dialog = await openPresets({ ...reviewer, autonomy: "edit", commands: ["gh"] });

  fireEvent.click(await dialog.findByRole("switch", { name: /Qualquer comando/ }));
  await waitFor(() => expect(dialog.queryByRole("checkbox", { name: "gh" })).toBeNull());
  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
  expect(update.mock.calls[0][1]).toMatchObject({ autonomy: "edit", commands: ["*"] });
});

test("no Codex o aviso diz que a lista liga a rede da sandbox", async () => {
  const dialog = await openPresets({ ...reviewer, agent: "codex", autonomy: "edit" });
  expect(await dialog.findByText(/Liberar um comando liga a rede da sandbox/)).toBeTruthy();
});
