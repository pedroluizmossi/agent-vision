import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type LabelRule } from "@/api";
import { createAppRouter } from "@/router";

const agent = createAgent();

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

function setupDaemon(rules: LabelRule[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  vi.spyOn(api, "labelRules").mockResolvedValue(rules);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openSection() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Tarefas" }));
  return screen.findByRole("region", { name: "Etiquetas automáticas" });
}

test("regras de etiqueta automática são criadas, removidas e salvas no daemon", async () => {
  setupDaemon([{ label: "antiga", agent: "codex" }]);
  const save = vi.spyOn(api, "setLabelRules").mockImplementation(async (rules) =>
    rules.map((r) => ({ ...r, label: r.label.trim().toLowerCase() })),
  );
  const section = await openSection();
  expect(within(section).getByRole("listitem", { name: "Regra 1" })).toBeTruthy();

  // Remove a regra antiga e cria uma nova.
  fireEvent.click(within(section).getByRole("button", { name: "Remover regra 1" }));
  expect(within(section).getByText("Nenhuma regra ainda.")).toBeTruthy();
  fireEvent.click(within(section).getByRole("button", { name: "Adicionar regra" }));
  const rule = within(section).getByRole("listitem", { name: "Regra 1" });
  fireEvent.input(within(rule).getByRole("textbox", { name: "Etiqueta" }), { target: { value: "Testes" } });
  fireEvent.input(within(rule).getByRole("textbox", { name: "Prompt contém" }), { target: { value: "teste" } });
  fireEvent.click(within(rule).getByRole("combobox", { name: "Projeto" }));
  fireEvent.click(await screen.findByRole("option", { name: "meu app" }));
  fireEvent.click(within(rule).getByRole("combobox", { name: "Agent" }));
  fireEvent.click(await screen.findByRole("option", { name: "Claude Code" }));

  fireEvent.click(within(section).getByRole("button", { name: "Salvar regras" }));
  await waitFor(() =>
    expect(save).toHaveBeenCalledWith([
      { label: "Testes", prompt_contains: "teste", project: "/projetos/meu app", agent: "claude_code" },
    ]),
  );
  expect(await within(section).findByRole("status")).toHaveProperty("textContent", "Regras salvas.");
  // O rascunho passa a ser o que o daemon devolveu, normalizado.
  expect((within(rule).getByRole("textbox", { name: "Etiqueta" }) as HTMLInputElement).value).toBe("testes");
});

test("erro do daemon ao salvar aparece na seção", async () => {
  setupDaemon([]);
  vi.spyOn(api, "setLabelRules").mockRejectedValue(new Error("a regra da etiqueta \"x\" precisa de pelo menos uma condição"));
  const section = await openSection();
  fireEvent.click(within(section).getByRole("button", { name: "Adicionar regra" }));
  fireEvent.input(within(section).getByRole("textbox", { name: "Etiqueta" }), { target: { value: "x" } });
  fireEvent.click(within(section).getByRole("button", { name: "Salvar regras" }));
  expect((await within(section).findByRole("alert")).textContent).toContain("precisa de pelo menos uma condição");
});
