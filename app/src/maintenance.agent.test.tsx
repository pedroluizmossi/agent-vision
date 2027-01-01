import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type BuildCleanup, type CloseWhenMerged, type HistoryRetention, type PruneReport } from "@/api";
import { MaintenancePanel } from "@/components/MaintenancePanel";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import i18n from "@/lib/i18n";
import { searchSettings } from "@/lib/settings-registry";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("manutenção conta antes de apagar tarefas antigas", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const prune = vi.spyOn(api, "prune")
    .mockResolvedValueOnce({ tasks: 4, subtasks: 2, skipped: 0, dry_run: true, freed_bytes: 0 })
    .mockResolvedValueOnce({ tasks: 3, subtasks: 2, skipped: 1, dry_run: false, freed_bytes: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Sistema" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Custo e manutenção" }));
  fireEvent.click(dialog.getByRole("radio", { name: "90 dias" }));
  fireEvent.click(dialog.getByRole("checkbox", { name: /aguardam revisão/ }));
  fireEvent.click(dialog.getByRole("button", { name: "Contar tarefas antigas" }));
  await waitFor(() => expect(prune).toHaveBeenCalledWith(90, true, true));
  expect((await dialog.findByText(/4 tarefas seriam apagadas, mais 2 subtarefas/)).textContent).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Apagar 4 tarefas" }));
  await waitFor(() => expect(prune).toHaveBeenLastCalledWith(90, true, false));
  expect(await dialog.findByText(/3 tarefas apagadas, mais 2 subtarefas\. 1 pulada porque/)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: /Apagar \d/ })).toBeNull();
});

test("worktrees abertas mostram tamanho e descartam só depois de confirmar", async () => {
  const task = { ...taskDefaults,
    id: "aaaaaaaa-2222-3333-4444-555555555555",
    agent: "codex" as const,
    prompt: "refatorar o login",
    cwd: "/projetos/app",
    role: null,
    model: null,
    autonomy: "full" as const,
    status: "review" as const,
    created_at: "2026-11-20T00:00:00Z",
    started_at: null,
    finished_at: null,
    exit_code: 0,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    worktree: {
      repo: "/projetos/app", name: "av-aaaa", path: "/wt/av-aaaa", dir: "/wt/av-aaaa", branch: "av/aaaaaaaa", base: "abc", commit: null, state: "active" as const,
      delivery: { pull: { number: 12, url: "https://github.com/acme/app/pull/12" }, commits: 2, files: 1, head: "def", turns: 1, at: "2026-11-21T00:00:00Z" },
    },
  };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const delivered = { ...task, id: "bbbbbbbb-0000-4000-8000-000000000000", worktree: { ...task.worktree, branch: "av/bbbbbbbb", delivery: { ...task.worktree.delivery, commits: 0, files: 0 } } };
  const report = vi.spyOn(api, "worktrees")
    .mockResolvedValueOnce({ open: [{ task, size_bytes: 2_500_000, size_partial: false }, { task: delivered, size_bytes: 0, size_partial: false }], orphans: ["/wt/av-velha"] })
    .mockResolvedValue({ open: [], orphans: [] });
  const discard = vi.spyOn(api, "discardWorktree").mockResolvedValue({ ...task, status: "completed", worktree: { ...task.worktree, state: "discarded" } });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Sistema" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Custo e manutenção" }));
  expect(await dialog.findByText("2 worktrees abertas ocupando 2,5 MB.")).toBeTruthy();
  expect(dialog.getByText("/wt/av-velha")).toBeTruthy();
  expect(dialog.getByText("O PR #12 foi mesclado, mas a worktree tem 2 commits e 1 arquivo fora dele.")).toBeTruthy();
  expect(dialog.getByText("O PR #12 foi mesclado. A tarefa se encerra um dia depois; uma mensagem nova adia.")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Descartar a worktree av/aaaaaaaa" }));
  expect(discard).not.toHaveBeenCalled();
  // Dá para voltar atrás.
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  expect(dialog.queryByRole("button", { name: "Descartar av/aaaaaaaa" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Descartar a worktree av/aaaaaaaa" }));
  fireEvent.click(dialog.getByRole("button", { name: "Descartar av/aaaaaaaa" }));
  await waitFor(() => expect(discard).toHaveBeenCalledWith(task.id));
  expect(await dialog.findByText("Nenhuma tarefa tem worktree aberta.")).toBeTruthy();
  expect(report).toHaveBeenCalledTimes(2);
});

test("importa presets, modelos e bots de um arquivo JSON e mostra os avisos", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "worktrees").mockResolvedValue({ open: [], orphans: [] });
  const imported = vi.spyOn(api, "importConfig").mockResolvedValue({
    presets_created: 1, presets_updated: 1, projects_updated: 1,
    label_rules_added: 2, favorites_added: 3, preferences_added: 1, connections_created: 2, skills_created: 1,
    links_created: 1, links_updated: 0, bots_created: 1, bots_updated: 1, schedules_created: 2, schedules_updated: 0,
    warnings: ["projeto /x: não está cadastrado aqui", "vínculo API → portal: o projeto /docs não está cadastrado aqui; ficou de fora"],
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Sistema" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Custo e manutenção" }));
  await dialog.findByRole("button", { name: "Importar arquivo" });
  const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
  const file = new File([JSON.stringify({ version: 1, presets: [] })], "config.json", { type: "application/json" });
  fireEvent.change(input, { target: { files: [file] } });
  await waitFor(() => expect(imported).toHaveBeenCalledWith({ version: 1, presets: [] }));
  expect(await dialog.findByText(/Importados 2 presets e as configurações de 1 projetos\./)).toBeTruthy();
  expect(dialog.getByText(/Acrescentadas 2 regras de etiqueta automática e 3 prompts favoritos\./)).toBeTruthy();
  expect(dialog.getByText(/Acrescentada 1 preferência para os agents\./)).toBeTruthy();
  expect(dialog.getByText(/Criadas 2 conexões, desligadas até você revisar, e 1 skills\./)).toBeTruthy();
  expect(dialog.getByText(/projeto \/x: não está cadastrado/)).toBeTruthy();
  expect(dialog.getByText(/Importados 2 bots, 1 vínculos e 2 agendamentos\./)).toBeTruthy();
  expect(dialog.getByText(/Os 2 agendamentos novos chegaram desligados/)).toBeTruthy();
  expect(dialog.getByText(/o projeto \/docs não está cadastrado aqui; ficou de fora/)).toBeTruthy();
});

test("trocar as opções durante a contagem não muda o que o Apagar apaga", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "worktrees").mockResolvedValue({ open: [], orphans: [] });
  let counted!: (report: PruneReport) => void;
  const prune = vi.spyOn(api, "prune").mockReturnValueOnce(new Promise((resolve) => { counted = resolve; }))
    .mockResolvedValue({ tasks: 3, subtasks: 0, skipped: 0, dry_run: false, freed_bytes: 12_000_000 });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><MaintenancePanel /></QueryClientProvider>);
  fireEvent.click(screen.getByRole("radio", { name: "180 dias" }));
  fireEvent.click(screen.getByRole("button", { name: "Contar tarefas antigas" }));
  fireEvent.click(screen.getByRole("radio", { name: "7 dias" }));
  fireEvent.click(screen.getByRole("checkbox", { name: /aguardam revisão/ }));
  counted({ tasks: 3, subtasks: 0, skipped: 0, dry_run: true, freed_bytes: 0 });
  // A tela já mostra 7 dias: o resultado diz de que prazo ele é.
  expect(await screen.findByText("Encerradas há mais de 180 dias: 3 tarefas seriam apagadas, mais 0 subtarefas.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Apagar 3 tarefas" }));
  await waitFor(() => expect(prune).toHaveBeenLastCalledWith(180, false, false));
  expect(await screen.findByText(/O banco devolveu 12 MB de disco\./)).toBeTruthy();
});

/** O bloco sozinho, com a retenção do histórico do daemon em `days`, ou com a leitura que `read` der. */
async function openRetention(days: number | null, read: Promise<HistoryRetention> = Promise.resolve({ days })) {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "historyRetention").mockReturnValue(read);
  render(<QueryClientProvider client={new QueryClient()}>{SETTINGS_PANELS.historyRetention!({})}</QueryClientProvider>);
  return within(screen.getByRole("region", { name: "Detalhe das ferramentas nas tarefas antigas" }));
}

test("encurtar sozinho nasce desligado e guarda o prazo no daemon", async () => {
  const save = vi.spyOn(api, "setHistoryRetention").mockImplementation(async (days) => ({ days }));
  const panel = await openRetention(null);
  const auto = panel.getByRole("combobox", { name: "Encurtar sozinho" });
  await waitFor(() => expect(auto.textContent).toContain("Desligado"));
  fireEvent.click(auto);
  fireEvent.click(await screen.findByRole("option", { name: "Depois de 90 dias" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(90));
  await waitFor(() => expect(auto.textContent).toContain("Depois de 90 dias"));
  fireEvent.click(auto);
  fireEvent.click(await screen.findByRole("option", { name: "Desligado" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith(null));
});

test("encurtar agora conta as tarefas e o espaço antes de mudar algo", async () => {
  const run = vi.spyOn(api, "shortenHistory")
    .mockResolvedValueOnce({ tasks: 12, bytes: 300_000_000, dry_run: true, freed_bytes: 0 })
    .mockResolvedValueOnce({ tasks: 12, bytes: 300_000_000, dry_run: false, freed_bytes: 310_000_000 });
  const panel = await openRetention(null);
  expect(panel.queryByRole("button", { name: /^Encurtar/ })).toBeNull();
  fireEvent.click(panel.getByRole("button", { name: "Contar" }));
  expect(await panel.findByText("Paradas há mais de 30 dias: 12 tarefas, 300 MB a encurtar.")).toBeTruthy();
  expect(run.mock.calls).toEqual([[30, true]]);
  fireEvent.click(panel.getByRole("button", { name: "Encurtar 12 tarefas" }));
  expect(await panel.findByText("12 tarefas encurtadas. O banco devolveu 310 MB de disco.")).toBeTruthy();
  expect(run).toHaveBeenLastCalledWith(30, false);
  expect(panel.queryByRole("button", { name: /^Encurtar/ })).toBeNull();
});

test("trocar o prazo depois de contar tira o botão de encurtar", async () => {
  vi.spyOn(api, "shortenHistory").mockResolvedValue({ tasks: 1, bytes: 5_000_000, dry_run: true, freed_bytes: 0 });
  const panel = await openRetention(null);
  fireEvent.click(panel.getByRole("button", { name: "Contar" }));
  expect(await panel.findByRole("button", { name: "Encurtar 1 tarefa" })).toBeTruthy();
  fireEvent.click(panel.getByRole("combobox", { name: "Paradas há mais de" }));
  fireEvent.click(await screen.findByRole("option", { name: "180 dias" }));
  await waitFor(() => expect(panel.queryByRole("button", { name: /^Encurtar/ })).toBeNull());
});

test("sem a resposta do daemon, encurtar sozinho não diz que está desligado", async () => {
  let fail!: (error: Error) => void;
  const panel = await openRetention(null, new Promise((_, reject) => { fail = reject; }));
  const auto = panel.getByRole("combobox", { name: "Encurtar sozinho" });
  const unknown = () => {
    expect(auto.textContent).not.toContain("Desligado");
    expect(auto.matches(":disabled, [aria-disabled=true], [data-disabled]")).toBe(true);
  };
  unknown();
  fail(new Error("daemon fora do ar"));
  expect((await panel.findByRole("alert")).textContent).toBe("daemon fora do ar");
  unknown();
});

test("a busca das Configurações acha a retenção, na página de manutenção", async () => {
  await i18n.changeLanguage("pt-BR");
  for (const word of ["encurtar", "retenção", "histórico", "banco", "espaço", "disco"]) {
    expect(searchSettings(word, i18n.t).find((s) => s.id === "historyRetention"), word).toMatchObject({ kind: "panel", section: "system", topic: "maintenance" });
  }
});

/** Um bloco da manutenção das worktrees sozinho. */
async function openUpkeep(id: "closeWhenMerged" | "buildCleanup", name: string) {
  await i18n.changeLanguage("pt-BR");
  render(<QueryClientProvider client={new QueryClient()}>{SETTINGS_PANELS[id]!({})}</QueryClientProvider>);
  return within(screen.getByRole("region", { name }));
}
const openBuilds = () => openUpkeep("buildCleanup", "Build das worktrees paradas");
const blocked = (control: HTMLElement) => control.matches(":disabled, [aria-disabled=true], [data-disabled]");

test("encerrar com o PR mesclado mostra e muda o valor do daemon", async () => {
  vi.spyOn(api, "closeWhenMerged").mockResolvedValue({ enabled: true });
  const save = vi.spyOn(api, "setCloseWhenMerged").mockImplementation(async (enabled) => ({ enabled }));
  const panel = await openUpkeep("closeWhenMerged", "Tarefas mescladas");
  const toggle = panel.getByRole("switch", { name: "Encerrar a tarefa quando o PR for mesclado" });
  await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("true"));
  expect(panel.queryByText("—")).toBeNull();
  fireEvent.click(toggle);
  await waitFor(() => expect(save).toHaveBeenCalledWith(false));
  await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("false"));
});

test("sem a resposta do daemon, as opções das worktrees ficam travadas e sem valor", async () => {
  let failMerged!: (error: Error) => void;
  let failBuilds!: (error: Error) => void;
  vi.spyOn(api, "closeWhenMerged").mockReturnValue(new Promise<CloseWhenMerged>((_, reject) => { failMerged = reject; }));
  vi.spyOn(api, "buildCleanup").mockReturnValue(new Promise<BuildCleanup>((_, reject) => { failBuilds = reject; }));
  const merged = await openUpkeep("closeWhenMerged", "Tarefas mescladas");
  const builds = await openBuilds();
  const unknown = () => {
    expect(merged.getByText("—")).toBeTruthy();
    expect(blocked(merged.getByRole("switch"))).toBe(true);
    const auto = builds.getByRole("combobox", { name: "Limpar sozinho" });
    expect(auto.textContent).not.toMatch(/Desligado|dia/);
    expect(blocked(auto)).toBe(true);
  };
  unknown();
  failMerged(new Error("fora do ar"));
  failBuilds(new Error("sem resposta"));
  expect((await merged.findByRole("alert")).textContent).toBe("fora do ar");
  expect((await builds.findByRole("alert")).textContent).toBe("sem resposta");
  unknown();
});

test("limpar o build sozinho guarda o prazo no daemon", async () => {
  vi.spyOn(api, "buildCleanup").mockResolvedValue({ days: 7 });
  const save = vi.spyOn(api, "setBuildCleanup").mockImplementation(async (days) => ({ days }));
  const panel = await openBuilds();
  const auto = panel.getByRole("combobox", { name: "Limpar sozinho" });
  await waitFor(() => expect(auto.textContent).toContain("Depois de 7 dias"));
  fireEvent.click(auto);
  fireEvent.click(await screen.findByRole("option", { name: "Desligado" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(null));
  await waitFor(() => expect(auto.textContent).toContain("Desligado"));
});

test("limpar o build agora conta antes e apaga o que contou", async () => {
  vi.spyOn(api, "buildCleanup").mockResolvedValue({ days: 7 });
  const run = vi.spyOn(api, "cleanBuilds")
    .mockResolvedValueOnce({ tasks: 3, bytes: 42_000_000_000, skipped: 1, dry_run: true })
    .mockRejectedValueOnce(new Error("disco ocupado"))
    .mockResolvedValueOnce({ tasks: 3, bytes: 42_000_000_000, skipped: 0, dry_run: false });
  const panel = await openBuilds();
  expect(panel.getByText(/O próximo build recomeça do zero\./)).toBeTruthy();
  fireEvent.click(panel.getByRole("combobox", { name: "Quais tarefas" }));
  fireEvent.click(await screen.findByRole("option", { name: "Todas as paradas" }));
  expect(panel.queryByRole("button", { name: /^Apagar/ })).toBeNull();
  fireEvent.click(panel.getByRole("button", { name: "Contar" }));
  expect(await panel.findByText("Todas as paradas: 3 tarefas, 42 GB a apagar. 1 pulada: em uso ou mexida há pouco.")).toBeTruthy();
  expect(run.mock.calls).toEqual([[0, true]]);
  fireEvent.click(panel.getByRole("button", { name: "Apagar o build de 3 tarefas" }));
  expect((await panel.findByRole("alert")).textContent).toBe("disco ocupado");
  expect(run).toHaveBeenLastCalledWith(0, false);
  expect(panel.queryByRole("button", { name: /^Apagar/ })).toBeNull();
  fireEvent.click(panel.getByRole("button", { name: "Contar" }));
  expect(await panel.findByText("Build de 3 tarefas apagado, 42 GB.")).toBeTruthy();
});

test("a busca das Configurações acha as opções das worktrees", async () => {
  await i18n.changeLanguage("pt-BR");
  const found = (word: string) => searchSettings(word, i18n.t).map((s) => s.id);
  for (const word of ["disco", "espaço", "worktree", "disk"]) expect(found(word), word).toEqual(expect.arrayContaining(["closeWhenMerged", "buildCleanup"]));
  for (const word of ["target", "build"]) expect(found(word), word).toContain("buildCleanup");
  for (const word of ["PR", "mesclado", "merged"]) expect(found(word), word).toContain("closeWhenMerged");
});
