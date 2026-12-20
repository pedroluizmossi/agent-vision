import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Preset, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { loadUserSettings } from "@/lib/user-settings";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "corrija", cwd: "/projetos/app",
  role: null, model: null, autonomy: "edit", status: "queued", created_at: new Date().toISOString(), started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};
const preset = (extra: Partial<Preset>): Preset => ({
  id: "x", name: "X", description: "", agent: "claude_code", model: null, effort: null, autonomy: "edit", isolated: false,
  instructions: "", delegates_to: [], code_index: false, created_at: "", updated_at: "", ...extra,
});
const reviewer = preset({ id: "r", name: "Revisor", builtin: "reviewer", autonomy: "read_only" });
const lead = preset({ id: "l", name: "Líder", builtin: "tech_lead", agent: "codex", autonomy: "full" });
let active: Task[] = [];
let defaults: Project["defaults"];

beforeEach(() => {
  vi.spyOn(api, "tasks").mockImplementation(async () => active);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1 });
  vi.spyOn(api, "projects").mockImplementation(async () => [{ id: "p1", name: "app", path: "/projetos/app", created_at: "2026-11-24T00:00:00Z", defaults }]);
  vi.spyOn(api, "presets").mockResolvedValue([reviewer, lead]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue({ branch: "main", head: "abc", files: [] } as never);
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
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
});

afterEach(() => {
  active = [];
  defaults = undefined;
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openDialog() {
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  return screen.findByRole("dialog", { name: "Delegar tarefa" });
}

async function openWithPrompt() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  const root = await openDialog();
  const dialog = within(root);
  const prompt = dialog.getByRole("textbox", { name: "Instruções" });
  fireEvent.input(prompt, { target: { value: "corrija" } });
  return { root, dialog, prompt };
}

const settings = (value: object) => localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, ...value }));
const modeOf = (dialog: ReturnType<typeof within>) => within(dialog.getByRole("radiogroup", { name: "Modo" })).queryByRole("radio", { checked: true })?.textContent ?? null;
const pick = async (dialog: ReturnType<typeof within>, name: string) => {
  const item = dialog.getByRole("radio", { name });
  await waitFor(() => expect(item).toHaveProperty("disabled", false));
  fireEvent.click(item);
  await waitFor(() => expect(modeOf(dialog)).toBe(name));
};
const send = async (dialog: ReturnType<typeof within>) => {
  const button = dialog.getByRole("button", { name: "Delegar" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
};

test("abre curto em Direto e cada modo preenche o pedido", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  const { dialog } = await openWithPrompt();
  expect(modeOf(dialog)).toBe("Direto");
  expect(dialog.queryByRole("radiogroup", { name: "Autonomia" })).toBeNull();
  await pick(dialog, "Coordenado");
  await pick(dialog, "Com revisão");
  expect(dialog.getByText(/worktree · revisão: Revisor/)).toBeTruthy();
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ agent: "claude_code", preset_id: null, isolated: true, review_with: "r", autonomy: "edit" });
  expect(submit.mock.calls[0][0]).not.toHaveProperty("mode");
  // O modo muda só o pedido: a preferência de worktree fica como estava.
  expect(loadUserSettings().delegateIsolated).toBe(false);
});

test("a preferência de worktree faz o Delegar começar isolado, e a chave muda só aquele pedido", async () => {
  settings({ delegateIsolated: true });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  const { dialog } = await openWithPrompt();
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ isolated: true });
  expect(loadUserSettings().delegateIsolated).toBe(true);
});

test("Coordenado envia o preset sem autonomia total", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  const { dialog } = await openWithPrompt();
  await pick(dialog, "Coordenado");
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ agent: "codex", preset_id: "l", isolated: false, autonomy: "edit" });
  expect(submit.mock.calls[0][0]).not.toHaveProperty("review_with");
});

test("fechar Opções mantém as escolhas, e autonomia total continua à vista", async () => {
  const { dialog } = await openWithPrompt();
  const options = dialog.getByRole("button", { name: "Opções" });
  fireEvent.click(options);
  fireEvent.click(await dialog.findByRole("radio", { name: "Total" }));
  fireEvent.input(dialog.getByRole("textbox", { name: /Critérios/ }), { target: { value: "passa" } });
  fireEvent.click(options);
  await waitFor(() => expect(dialog.queryByRole("radio", { name: "Total" })).toBeNull());
  expect(dialog.getByText("Autonomia total: sem sandbox nem aprovações.")).toBeTruthy();
  expect(dialog.getByText(/1 critério/)).toBeTruthy();
  fireEvent.click(options);
  expect((await dialog.findByRole("radio", { name: "Total" })).getAttribute("aria-checked")).toBe("true");
});

test("a worktree mudada depois de um modo vale e vira Personalizado", async () => {
  const { dialog } = await openWithPrompt();
  await pick(dialog, "Direto");
  fireEvent.click(dialog.getByRole("button", { name: "Opções" }));
  const isolate = await dialog.findByRole("switch", { name: "Isolar numa worktree" });
  await pick(dialog, "Com revisão");
  await pick(dialog, "Direto");
  fireEvent.click(isolate);
  await waitFor(() => expect(modeOf(dialog)).toBeNull());
  expect(isolate.getAttribute("aria-checked")).toBe("true");
  expect(dialog.getByText("Personalizado")).toBeTruthy();
});

test("sem repositório e sem presets os modos dizem por quê", async () => {
  vi.mocked(api.projectGit).mockResolvedValue(null);
  vi.mocked(api.presets).mockResolvedValue([]);
  const { dialog } = await openWithPrompt();
  expect(await dialog.findByText(/Com revisão exige um repositório git/)).toBeTruthy();
  expect(dialog.getByText(/Coordenado precisa de um preset coordenador/)).toBeTruthy();
  expect(dialog.getByRole("radio", { name: "Com revisão" })).toHaveProperty("disabled", true);
});

test("outra tarefa que escreve na pasta avisa, e a worktree tira o aviso", async () => {
  active = [{ ...task, status: "running" }];
  const { dialog } = await openWithPrompt();
  const notice = await dialog.findByText(/Outra tarefa já escreve nesta pasta/);
  expect(within(notice.parentElement!).getByRole("link").getAttribute("href")).toBe(`#/tasks/${task.id}`);
  await pick(dialog, "Com revisão");
  expect(dialog.queryByText(/Outra tarefa já escreve nesta pasta/)).toBeNull();
});

test("o modo padrão e as Opções expandidas vêm das preferências", async () => {
  settings({ delegateMode: "review", delegateOptionsOpen: true });
  const { dialog } = await openWithPrompt();
  expect(modeOf(dialog)).toBe("Com revisão");
  expect(dialog.getByRole("radiogroup", { name: "Autonomia" })).toBeTruthy();
});

test("o padrão do projeto vence o modo padrão", async () => {
  settings({ delegateMode: "review" });
  defaults = { isolated: false };
  const { dialog } = await openWithPrompt();
  expect(modeOf(dialog)).toBe("Direto");
});

test("a delegação de um plugin só devolve o id depois de confirmar o envio", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  vi.spyOn(api, "plugins").mockResolvedValue([{
    dir: "/dados/plugins/fluxo", id: "fluxo", status: "enabled", enabled: true, changes: [], runtime: "running",
    has_settings: false, actions: [{ id: "lista", label: "Minha lista", location: "screen", navigation: true, icon: "list_checks" }],
  }]);
  const invoke = vi.spyOn(api, "pluginAction").mockResolvedValue({ text: "", fields: {},
    blocks: [{ type: "delegate", id: "retorno", prompt: "Revisar os testes" }] });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("link", { name: "Minha lista" }));
  fireEvent.click(await screen.findByRole("button", { name: "Revisar delegação" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  expect(dialog.getByRole("textbox", { name: "Instruções" })).toHaveProperty("value", "Revisar os testes");
  expect(submit).not.toHaveBeenCalled();
  await send(dialog);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("fluxo", "lista", undefined, true,
    { id: "retorno", values: { task: task.id } }));
});
