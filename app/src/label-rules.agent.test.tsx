import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ImportReport, type LabelRule } from "@/api";
import { keys } from "@/lib/daemon/cache";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

function renderApp(client = new QueryClient({ defaultOptions: { queries: { retry: false } } })) {
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

function setupDaemon(rules: LabelRule[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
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

async function openSection(client?: QueryClient) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp(client);
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Trabalho" }));
  fireEvent.click(within(dialog).getByRole("tab", { name: "Planejamento e quadro" }));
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

test("as regras e os favoritos que vieram num arquivo importado não somem ao salvar depois", async () => {
  let rules: LabelRule[] = [{ label: "antiga", agent: "codex" }];
  setupDaemon([]);
  vi.spyOn(api, "labelRules").mockImplementation(async () => rules);
  const favorites = vi.spyOn(api, "favoritePrompts").mockResolvedValue(["antigo"]);
  vi.spyOn(api, "worktrees").mockResolvedValue({ open: [], orphans: [] });
  vi.spyOn(api, "importConfig").mockImplementation(async () => {
    rules = [...rules, { label: "importada", agent: "codex" }];
    favorites.mockResolvedValue(["antigo", "importado"]);
    return { label_rules_added: 1, favorites_added: 1, warnings: [] } as unknown as ImportReport;
  });
  const save = vi.spyOn(api, "setLabelRules").mockImplementation(async (next) => next);
  // Como no app: o que está no cache não envelhece sozinho.
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  await client.prefetchQuery({ queryKey: keys.favorites, queryFn: () => api.favoritePrompts() });
  expect(within(await openSection(client)).getByDisplayValue("antiga")).toBeTruthy();

  const dialog = within(screen.getByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Sistema" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Custo e manutenção" }));
  await dialog.findByRole("button", { name: "Importar arquivo" });
  fireEvent.change(document.querySelector('input[type="file"]')!, { target: { files: [new File(["{}"], "config.json", { type: "application/json" })] } });
  await dialog.findByText(/Acrescentadas 1 regra/);
  // Os favoritos são relidos na hora, sem esperar o Delegar abrir.
  await waitFor(() => expect(client.getQueryData(keys.favorites)).toEqual(["antigo", "importado"]));

  fireEvent.click(dialog.getByRole("tab", { name: "Trabalho" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Planejamento e quadro" }));
  const section = within(await screen.findByRole("region", { name: "Etiquetas automáticas" }));
  expect(await section.findByDisplayValue("importada")).toBeTruthy();
  fireEvent.click(section.getByRole("button", { name: "Remover regra 1" }));
  fireEvent.click(section.getByRole("button", { name: "Salvar regras" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith([{ label: "importada", agent: "codex" }]));
});

test("sem conseguir reler as regras, a seção diz o erro em vez de abrir as de antes para salvar", async () => {
  setupDaemon([]);
  vi.spyOn(api, "labelRules").mockRejectedValue(new Error("fora do ar"));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  client.setQueryData(["label-rules"], [{ label: "antiga", agent: "codex" }], { updatedAt: 1 });
  // Sem as regras a região não abre: sobra o erro no lugar dela.
  await openSection(client).catch(() => undefined);
  expect(screen.getByText("Não deu para carregar as regras de etiqueta automática.")).toBeTruthy();
  expect(screen.queryByDisplayValue("antiga")).toBeNull();
});
