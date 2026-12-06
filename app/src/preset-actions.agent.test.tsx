import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Preset } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const reviewer: Preset = {
  id: "rev", name: "Revisor", description: "revisa diffs", agent: "codex", model: "gpt-6.2-sol", effort: "high", autonomy: "read_only",
  isolated: false, instructions: "Seja direto.", delegates_to: [], max_cost_usd: 2, code_index: false, created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("duplicar cria uma cópia editável e usar agora abre o Delegar com o preset", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  const presets = [reviewer];
  vi.spyOn(api, "presets").mockImplementation(async () => [...presets]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  vi.spyOn(api, "presetUsage").mockResolvedValue([{ preset_id: "rev", tasks: 3, failed: 1, cost_usd: 1.5, api_equivalent_usd: 0 }]);
  const copy: Preset = { ...reviewer, id: "copia", name: "Revisor (cópia)" };
  const duplicate = vi.spyOn(api, "duplicatePreset").mockImplementation(async () => {
    presets.push(copy);
    return copy;
  });
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...copy, ...input, id }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  // Os agents são uma tela da área de bots (`#/agents`), não mais um diálogo do cabeçalho.
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([]);
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/agents"] }))} /></QueryClientProvider>);
  await screen.findByRole("heading", { level: 1, name: "Agents" });
  const dialog = within(document.body);
  const item = within(await dialog.findByRole("listbox", { name: "Presets" })).getAllByRole("option")[0];
  await waitFor(() => expect(item.textContent).toMatch(/30 dias: 3 tarefas · US\$\s1,50 · 1 falhou/));
  fireEvent.click(await dialog.findByRole("button", { name: "Duplicar" }));
  // A cópia nasce no daemon e já abre para edição.
  await waitFor(() => expect(duplicate).toHaveBeenCalledWith("rev"));
  await waitFor(() => expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Nome" }).value).toBe("Revisor (cópia)"));
  expect(dialog.getByRole("form", { name: "Preset Revisor (cópia)" })).toBeTruthy();
  fireEvent.input(dialog.getByRole("textbox", { name: "Nome" }), { target: { value: "Revisor rápido" } });
  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][0]).toBe("copia");
  expect(update.mock.calls[0][1]).toMatchObject({ name: "Revisor rápido", agent: "codex", instructions: "Seja direto.", max_cost_usd: 2 });

  fireEvent.click((await dialog.findAllByRole("option", { name: /Revisor/ }))[0]);
  fireEvent.click(await dialog.findByRole("button", { name: "Usar agora" }));
  const delegate = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await waitFor(() => expect(delegate.getByRole<HTMLInputElement>("combobox", { name: "Preset ou função" }).value).toBe("Revisor"));
  expect(delegate.getByRole("radio", { name: /Codex/ }).getAttribute("aria-checked")).toBe("true");
});

test("escolher um preset na lista do Delegar preenche só o nome e liga o preset", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([reviewer]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const open = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(open).toHaveProperty("disabled", false));
  fireEvent.click(open);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  const role = dialog.getByRole<HTMLInputElement>("combobox", { name: "Preset ou função" });
  fireEvent.focus(role);
  fireEvent.click(await screen.findByRole("option", { name: /Revisor/ }));
  // Antes o campo recebia "Revisorrevisa diffs" (nome + descrição) e a tarefa saía sem preset.
  await waitFor(() => expect(role.value).toBe("Revisor"));
  expect(dialog.getByText(/Preset Revisor: as instruções e os limites dele vão com a tarefa/)).toBeTruthy();
});
