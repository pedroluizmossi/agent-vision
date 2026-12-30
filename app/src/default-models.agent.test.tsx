import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("modelos padrão por agent são validados ao ler", () => {
  localStorage.setItem("av.settings", JSON.stringify({ defaultModels: { codex: " gpt-6.2-sol ", outro: "x", omp: 3, claude_code: "" } }));
  expect(loadUserSettings().defaultModels).toEqual({ codex: "gpt-6.2-sol" });
});

test("modelo padrão do agent é gravado na hora e preenchido no Delegar", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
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
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const settings = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(settings.getByRole("tab", { name: "CLIs" }));
  fireEvent.click(settings.getByRole("tab", { name: "Codex" }));
  // Um id fora do catálogo também vale, com Enter.
  const field = settings.getByRole("combobox", { name: "Modelo padrão" });
  fireEvent.change(field, { target: { value: "gpt-6.2-sol" } });
  fireEvent.keyDown(field, { key: "Enter" });
  // Mora no daemon: bots, agendamentos e `av run` usam o mesmo.
  await waitFor(async () => expect((await api.runDefaults()).defaults).toMatchObject({ models: { codex: "gpt-6.2-sol" } }));
  expect(localStorage.getItem("av.settings")).not.toContain("gpt-6.2-sol");

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  fireEvent.click(await dialog.findByRole("radio", { name: /Codex/ }));
  await waitFor(() => expect(dialog.getByRole<HTMLInputElement>("combobox", { name: "Modelo" }).value).toBe("gpt-6.2-sol"));
});
