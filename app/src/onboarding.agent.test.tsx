import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentLogin, type ClaudeAccounts, type CliLink, type Job, type Preset, type Project, type SetupTools, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { getSetupState, type SetupStep } from "@/lib/setup-wizard";
import { loadUserSettings } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const app: Project = { id: "p1", name: "app", path: "/home/ana/app", created_at: "2026-11-24T00:00:00Z" };
const reviewer: Preset = {
  id: "pr1", name: "Revisor", description: "Revisa o diff e aponta problemas.", agent: "codex", model: null, effort: null,
  autonomy: "read_only", isolated: false, instructions: "", delegates_to: [],
  builtin: "reviewer", created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};
const accounts: ClaudeAccounts = {
  automatic: true,
  accounts: [
    { name: "claude", path: "/home/ana/.claude", login: "claude auth login", primary: true, detected: true, has_sessions: true, statusline: "none", cache_ttl_effective: "5m", cache_ttl_default: "5m" },
    { name: "claude-work", path: "/home/ana/.claude-work", login: "CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login", label: "Trabalho", primary: false, detected: true, has_sessions: true, statusline: "none", cache_ttl_effective: "5m", cache_ttl_default: "5m" },
  ],
};

// O padrão dos testes é o assistente já dispensado (`test/setup.ts`); aqui vale a primeira abertura.
beforeEach(() => localStorage.removeItem("av.setup"));

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const loggedIn = (kind: AgentLogin["kind"]): AgentLogin =>
  kind === "claude_code"
    ? { kind, supported: true, accounts: [
        { account: "claude", state: "logged_in", method: "subscription" },
        { account: "claude-work", state: "logged_out" },
      ] }
    : { kind, supported: true, accounts: [{ state: "logged_in", method: "api_key" }] };

const found = { path: "/bin/x", needs_restart: false };
const absent = { path: null, needs_restart: false };
const ready: SetupTools = { os: "linux", git: found, npm: found, winget: absent };
const link = (agent: CliLink["agent"], over: Partial<CliLink> = {}): CliLink => ({
  agent, available: true, linked: false, config: "/c", command_found: false, skill: "missing", skill_path: "/s", session_hooks: false, ...over,
});

/** WebSocket falso: abre sozinho, ou fica fechado (daemon fora do ar) enquanto `daemon.up` for falso. */
const daemon = { up: true };

function setup({ projects = [] as Project[], logins = loggedIn, presets = [] as Preset[], av = "/bin/av" as string | null, clis = [] as CliLink[], tools = ready, up = true } = {}) {
  daemon.up = up;
  let list = projects;
  const down = <T,>(value: () => T) => async () => {
    if (!daemon.up) throw new ApiError("daemon fora do ar", 0);
    return value();
  };
  vi.spyOn(api, "tasks").mockImplementation(down(() => []));
  vi.spyOn(api, "taskCounts").mockImplementation(down(() => taskCountsDefaults));
  vi.spyOn(api, "projects").mockImplementation(down(() => list));
  const addProject = vi.spyOn(api, "addProject").mockImplementation(async (path) => {
    const project = { ...app, path };
    list = [project];
    return project;
  });
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockImplementation(down(() => [
    { kind: "claude_code" as const, label: "Claude Code", binary: "claude", path: "/bin/claude", available: true,
      accounts: [{ name: "claude" }, { name: "claude-work", label: "Trabalho" }] },
    { kind: "codex" as const, label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp" as const, label: "Oh My Pi", binary: "omp", path: null, available: false },
  ]));
  vi.spyOn(api, "agentVersion").mockResolvedValue({ version: "1.2.3" });
  const login = vi.spyOn(api, "agentLogin").mockImplementation(async (kind) => logins(kind));
  vi.spyOn(api, "sessionFolders").mockResolvedValue([
    { path: "/home/ana/app", agents: ["claude_code", "codex"], last_used_at: new Date().toISOString() },
  ]);
  vi.spyOn(api, "projectGit").mockResolvedValue({ root: "/home/ana/app", branch: "main", head: null, upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0 });
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: ["AGENTS.md", "src/main.rs"], truncated: false });
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([
    { provider: "github", name: "GitHub", label: "ana/app", url: "https://github.com/ana/app", binary: "gh", available: true, sprint: false, mine: false },
  ]);
  const cliLinks = vi.spyOn(api, "cliLinks").mockResolvedValue({ av, clis });
  vi.spyOn(api, "setupTools").mockResolvedValue(tools);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "connections").mockResolvedValue([]);
  vi.spyOn(api, "systemTools").mockResolvedValue({ integrations: [], editor: { command: "code", path: null } });
  vi.spyOn(api, "presets").mockResolvedValue(presets);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(accounts);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onclose?: () => void;
    constructor() {
      queueMicrotask(() => (daemon.up ? this.onopen?.() : this.onclose?.()));
    }
    close() {}
  });
  if (!localStorage.getItem("av.settings")) localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
  return { addProject, login, cliLinks };
}

const WIZARD = "Configurar o agent-vision";
const wizard = async (name = WIZARD) => within(await screen.findByRole("dialog", { name }));
const stepTitle = (name: string) => screen.findByRole("heading", { name: new RegExp(`· ${name}$`) });
/** Abre o assistente num passo, como a paleta e o cartão Primeiros passos fazem. */
async function openStep(step: SetupStep) {
  await screen.findByRole("button", { name: "Configurações" });
  act(() => runAction("help.setup", step));
}

test("o primeiro passo troca idioma e tema na hora, e o assistente passa a falar o idioma escolhido", async () => {
  setup();
  await wizard();
  expect(await stepTitle("Idioma, tema e avisos")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Passo 1 de 6 · Idioma, tema e avisos" })).toBeTruthy();
  {
    const result = await agent.act({ steps: [{ ref: "Modo", action: "setValue", args: ["Escuro"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(loadUserSettings().theme).toBe("dark");
  fireEvent.click(screen.getByRole("radio", { name: "Areia" }));
  expect(loadUserSettings().preset).toBe("sand");
  {
    const result = await agent.act({ steps: [{ ref: "Idioma", action: "setValue", args: ["Inglês"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const view = await wizard("Set up agent-vision");
  expect(await stepTitle("Language, theme and alerts")).toBeTruthy();
  expect(loadUserSettings().language).toBe("en");
  fireEvent.click(view.getByRole("button", { name: "Continue" }));
  await stepTitle("CLIs");
  expect(getSetupState().confirmed).toEqual(["preferences"]);
});

test("o primeiro passo pede a permissão de notificação por clique, mostra o estado e testa o aviso", async () => {
  const shown: string[] = [];
  const request = vi.fn(async () => {
    Fake.permission = "granted";
    return "granted" as const;
  });
  class Fake {
    static permission: NotificationPermission = "default";
    static requestPermission = request;
    constructor(title: string) {
      shown.push(title);
    }
  }
  vi.stubGlobal("Notification", Fake);
  setup();
  const view = await wizard();
  const alerts = within(view.getByRole("region", { name: "Quando uma tarefa termina" }));
  expect(alerts.getByRole("switch", { name: "Avisar quando uma tarefa termina" }).getAttribute("aria-checked")).toBe("true");
  expect(alerts.getByText("Ainda não pedida")).toBeTruthy();
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(alerts.getByRole("button", { name: "Pedir permissão" }));
  expect(await alerts.findByText("Concedida")).toBeTruthy();
  expect(request).toHaveBeenCalledTimes(1);
  expect(alerts.queryByRole("button", { name: "Pedir permissão" })).toBeNull();
  fireEvent.click(alerts.getByRole("button", { name: "Testar notificação" }));
  await waitFor(() => expect(shown).toEqual(["Notificação de teste"]));
});

test("sem notificação no ambiente, o passo diz que não há suporte e não oferece o pedido", async () => {
  vi.stubGlobal("Notification", undefined);
  // `"Notification" in window` continua verdadeiro com o valor indefinido: tira a propriedade.
  delete (window as { Notification?: unknown }).Notification;
  setup();
  const view = await wizard();
  const alerts = within(view.getByRole("region", { name: "Quando uma tarefa termina" }));
  expect(alerts.getByText("Não suportada aqui")).toBeTruthy();
  expect(alerts.queryByRole("button", { name: "Pedir permissão" })).toBeNull();
});

test("com o daemon fora do ar, a primeira abertura mostra o assistente, diz o que fazer e segue quando ele volta", async () => {
  // O assistente é carregado sob demanda: no jsdom, a primeira carga em meio às falhas de conexão não termina,
  // então ele é aberto uma vez com o daemon no ar (no navegador, a primeira carga já vem sem daemon).
  setup();
  await openStep("preferences");
  await wizard();
  cleanup();
  localStorage.clear();
  setup({ up: false });
  const view = await wizard();
  expect(await stepTitle("Idioma, tema e avisos")).toBeTruthy();
  expect(view.getByText(/O daemon ainda não respondeu em/)).toBeTruthy();
  // O trilho marca os passos que esperam o daemon.
  expect(view.getByRole("button", { name: /^CLIs\s*\(esperando o daemon\)$/ })).toBeTruthy();
  fireEvent.click(view.getByRole("button", { name: "Continuar" }));
  await stepTitle("CLIs");
  const offline = within((await view.findByRole("heading", { name: "O daemon não respondeu" })).closest("section")!);
  expect(offline.getByText("127.0.0.1:7317")).toBeTruthy();
  expect(offline.getByText(/No navegador a interface não sobe o daemon/)).toBeTruthy();
  expect(offline.getByText("av daemon")).toBeTruthy();
  expect(view.queryByRole("list", { name: "CLIs dos agents" })).toBeNull();
  daemon.up = true;
  const clis = within(await view.findByRole("list", { name: "CLIs dos agents" }, { timeout: 4000 }));
  expect(await within(clis.getByRole("listitem", { name: "Codex" })).findByText("versão 1.2.3", {}, { timeout: 4000 })).toBeTruthy();
  expect(view.queryByRole("heading", { name: "O daemon não respondeu" })).toBeNull();
  expect(getSetupState()).toMatchObject({ status: "new", confirmed: ["preferences"] });
});

test("com o daemon fora do ar, quem já fechou o assistente não o vê abrir", async () => {
  localStorage.setItem("av.setup", JSON.stringify({ status: "dismissed" }));
  setup({ up: false });
  await screen.findByText(/Não foi possível conectar ao daemon/);
  expect(screen.queryByRole("dialog", { name: WIZARD })).toBeNull();
});

test("o passo CLIs mostra as CLIs, a versão, as contas e o login de cada uma", async () => {
  const { login } = setup();
  await openStep("agents");
  const view = await wizard();
  await stepTitle("CLIs");
  const claude = within(view.getByRole("listitem", { name: "Claude Code" }));
  expect(await claude.findByText("versão 1.2.3")).toBeTruthy();
  expect(claude.getByText("2 contas: claude, Trabalho")).toBeTruthy();
  expect(await claude.findByText("Com login por assinatura")).toBeTruthy();
  expect(claude.getByText("Sem login: rode claude auth login num terminal")).toBeTruthy();
  expect(await within(view.getByRole("listitem", { name: "Codex" })).findByText("Com login por chave de API")).toBeTruthy();
  const omp = within(view.getByRole("listitem", { name: "Oh My Pi" }));
  expect(omp.getByText("Não encontrada")).toBeTruthy();
  // Sem CLI não há o que conferir.
  expect(login).not.toHaveBeenCalledWith("omp");
  fireEvent.click(view.getByRole("button", { name: "Conferir de novo" }));
  await waitFor(() => expect(login.mock.calls.filter(([kind]) => kind === "codex").length).toBe(2));
});

test("com mais de uma conta do Claude Code, o passo CLIs dá apelido e escolhe a conta padrão", async () => {
  const save = vi.spyOn(api, "setClaudeAccounts").mockImplementation(async (setting) => ({
    ...accounts,
    accounts: accounts.accounts.map((a) => ({ ...a, label: setting.folders.find((f) => f.path === a.path)?.label ?? undefined })),
  }));
  setup();
  await openStep("agents");
  const view = await wizard();
  const section = within((await view.findByRole("heading", { name: "Contas do Claude Code" })).closest("section")!);
  const label = await section.findByRole("textbox", { name: "Apelido de claude" });
  fireEvent.change(label, { target: { value: "Pessoal" } });
  fireEvent.click(section.getByRole("button", { name: "Salvar contas" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0]![0].folders).toContainEqual({ path: "/home/ana/.claude", label: "Pessoal" });
  // O compacto fica sem a escolha das pastas e sem o statusline (estão em Configurações → CLIs → Claude Code).
  expect(section.queryByRole("switch", { name: "Achar as pastas sozinho" })).toBeNull();
  {
    const result = await agent.act({ steps: [{ ref: "Conta das tarefas novas", action: "setValue", args: ["Trabalho"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(async () => expect((await api.runDefaults()).defaults).toMatchObject({ account: "claude-work" }));
});

test("todo passo pode ser pulado, dá para voltar, e fechar dispensa o assistente", async () => {
  setup();
  const view = await wizard();
  fireEvent.click(view.getByRole("button", { name: "Pular" }));
  await stepTitle("CLIs");
  fireEvent.click(view.getByRole("button", { name: "Pular" }));
  await stepTitle("Projeto");
  fireEvent.click(view.getByRole("button", { name: "Voltar" }));
  await stepTitle("CLIs");
  fireEvent.click(view.getByRole("button", { name: /^Ligações/ }));
  await stepTitle("Ligações \\(opcional\\)");
  fireEvent.click(view.getByRole("button", { name: "Pular" }));
  await stepTitle("Primeira tarefa");
  expect(getSetupState()).toMatchObject({ status: "new", skipped: ["preferences", "agents", "links"] });
  fireEvent.click(view.getByRole("button", { name: "Fechar o assistente" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: WIZARD })).toBeNull());
  expect(getSetupState().status).toBe("dismissed");
  // Dispensado, a tela vazia volta com o guia de pendências.
  expect(await screen.findByRole("heading", { name: "Primeiros passos" })).toBeTruthy();
});

test("o passo Como você delega grava agent, autonomia e worktree, mostra o login e os presets", async () => {
  setup({ presets: [reviewer] });
  await openStep("defaults");
  const view = await wizard();
  await stepTitle("Como você delega");
  const agents = within(view.getByRole("radiogroup", { name: "CLI padrão" }));
  await waitFor(() => expect(agents.getAllByText("Com login")).toHaveLength(2));
  const presets = within(await view.findByRole("list", { name: "Presets prontos" }));
  const item = within(presets.getByRole("listitem", { name: "Revisor" }));
  expect(item.getByText("Revisa o diff e aponta problemas.")).toBeTruthy();
  expect(item.getByText("Codex")).toBeTruthy();
  expect(item.getByText("Padrão")).toBeTruthy();
  const result = await agent.act({ steps: [
    { ref: "CLI padrão", action: "setValue", args: ["Codex"] },
    { ref: "Autonomia padrão", action: "setValue", args: ["Somente leitura"] },
    { ref: "Isolar as tarefas numa worktree", action: "setChecked", args: [true] },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(async () => expect((await api.runDefaults()).defaults).toMatchObject({ agent: "codex" }));
  expect(loadUserSettings()).toMatchObject({ autonomy: "read_only", delegateIsolated: true });
  fireEvent.click(view.getByRole("button", { name: "Gerenciar presets" }));
  // O editor de agents abre por cima do assistente, sem perder o passo.
  expect(await screen.findByRole("dialog", { name: "Agents" })).toBeTruthy();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Agents" })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  await stepTitle("Ligações \\(opcional\\)");
  expect(getSetupState().confirmed).toEqual(["defaults"]);
});

test("sem login na CLI padrão, o passo Como você delega avisa e prefere um agent com login", async () => {
  setup({
    logins: (kind) => (kind === "claude_code"
      ? { kind, supported: true, accounts: [{ account: "claude", state: "logged_out" }, { account: "claude-work", state: "logged_out" }] }
      : loggedIn(kind)),
  });
  await openStep("defaults");
  const view = await wizard();
  const agents = within(view.getByRole("radiogroup", { name: "CLI padrão" }));
  expect(await agents.findByText("Sem login")).toBeTruthy();
  await waitFor(async () => expect((await api.runDefaults()).defaults.agent).toBe("codex"));
  expect((agents.getByRole("radio", { name: "Codex" }) as HTMLElement).getAttribute("aria-checked")).toBe("true");
});

test("antes de delegar com um agent sem login, a primeira tarefa avisa com o comando e o atalho para Agents", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", claudeAccount: "claude-work" }));
  setup({ projects: [app] });
  await openStep("task");
  const view = await wizard();
  const note = within(await view.findByRole("note", { name: "Falta o login" }));
  expect(note.getByText(/O Claude Code está sem login na conta claude-work/)).toBeTruthy();
  expect(await note.findByText("CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login")).toBeTruthy();
  fireEvent.click(note.getByRole("button", { name: "Ir ao passo CLIs" }));
  await stepTitle("CLIs");
});

test("com login, ou num agent que não confere login, a primeira tarefa não avisa", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "codex" }));
  setup({ projects: [app] });
  await openStep("task");
  const view = await wizard();
  expect(await view.findByText("Em app, com o Codex.")).toBeTruthy();
  await waitFor(() => expect(api.agentLogin).toHaveBeenCalledWith("codex"));
  expect(view.queryByRole("note", { name: "Falta o login" })).toBeNull();
});

test("uma pasta com sessões das CLIs vira projeto e o assistente mostra o que o daemon vê nela", async () => {
  const { addProject } = setup();
  await openStep("project");
  const view = await wizard();
  const suggestions = within(await view.findByRole("list", { name: "Pastas com sessões das CLIs" }));
  expect(suggestions.getByText("/home/ana/app")).toBeTruthy();
  fireEvent.click(suggestions.getByRole("button", { name: "Cadastrar /home/ana/app" }));
  await waitFor(() => expect(addProject).toHaveBeenCalledWith("/home/ana/app"));
  const detected = within((await view.findByRole("heading", { name: "O que o daemon vê em app" })).closest("section")!);
  expect(await detected.findByText("Repositório git, branch main: as tarefas podem rodar numa worktree.")).toBeTruthy();
  expect(await detected.findByText("Instruções para agents: AGENTS.md.")).toBeTruthy();
  expect(await detected.findByText("Remoto GitHub: ana/app")).toBeTruthy();
});

test("sem o av, o passo Ligações o instala com um clique e libera as CLIs", async () => {
  const job: Job = { id: "j1", kind: "av.install", target: "", status: "running", started_at: "2027-01-01T00:00:00Z", cancellable: false, cancel_requested: false, progress: { step: 40, total: 100 } };
  const install = vi.spyOn(api, "installAv").mockRejectedValueOnce(new ApiError("sem rede", 400)).mockResolvedValue(job);
  const { cliLinks } = setup({ av: null, clis: [link("claude_code")] });
  await openStep("links");
  const view = await wizard();
  const alert = within((await view.findByText("O comando av não foi encontrado.")).closest<HTMLElement>("[role=alert]")!);
  expect(view.getByRole("button", { name: "Ligar Claude Code" })).toHaveProperty("disabled", true);
  fireEvent.click(alert.getByRole("button", { name: "Instalar o av" }));
  expect(await alert.findByText("sem rede")).toBeTruthy();
  fireEvent.click(alert.getByRole("button", { name: "Instalar o av" }));
  expect(await alert.findByRole("button", { name: "Baixando… 40%" })).toHaveProperty("disabled", true);
  expect(install).toHaveBeenCalledTimes(2);
  // Terminado o job, a lista é relida sozinha.
  cliLinks.mockResolvedValue({ av: "/home/ana/.local/bin/av", clis: [link("claude_code")] });
  vi.mocked(api.jobs).mockResolvedValue([{ ...job, status: "done", finished_at: "2027-01-01T00:01:00Z" }]);
  await waitFor(() => expect(view.queryByText("O comando av não foi encontrado.")).toBeNull(), { timeout: 8000 });
  expect(view.getByRole("button", { name: "Ligar Claude Code" })).toHaveProperty("disabled", false);
}, 15_000);

test("o passo Ligações mostra um botão por CLI encontrada, e os eventos só depois de ligar", async () => {
  const set = vi.spyOn(api, "setCliLink").mockResolvedValue({
    av: "/bin/av", clis: [link("claude_code", { linked: true, command_found: true, skill: "current" }), link("codex", { available: false })],
  });
  setup({ clis: [link("claude_code"), link("codex", { available: false })] });
  await openStep("links");
  const view = await wizard();
  const clis = within(await view.findByRole("list", { name: "Suas CLIs" }));
  expect(clis.getAllByRole("listitem")).toHaveLength(1);
  expect(clis.getAllByRole("button").map((button) => button.textContent)).toEqual(["Ligar Claude Code"]);
  const missing = view.getByRole("button", { name: "1 CLI não encontrada" });
  expect(missing.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(missing);
  expect(view.getByText("Codex. Para instalar, volte ao passo CLIs.")).toBeTruthy();
  fireEvent.click(clis.getByRole("button", { name: "Ligar Claude Code" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith("claude_code", true, undefined));
  expect(await clis.findByRole("button", { name: "Ativar eventos de sessão do Claude Code" })).toBeTruthy();
});

test("o passo CLIs só sugere o que funciona no computador e avisa que falta o Git", async () => {
  setup({ tools: { os: "windows", git: absent, npm: absent, winget: found } });
  vi.mocked(api.agents).mockResolvedValue([{ kind: "codex", label: "Codex", binary: "codex", path: null, available: false }]);
  await openStep("agents");
  const view = await wizard();
  expect(await view.findByText("winget install --id OpenAI.Codex -e")).toBeTruthy();
  const git = within(view.getByRole("note", { name: "O Git não foi encontrado" }));
  expect(git.getByText("winget install --id Git.Git -e")).toBeTruthy();
  vi.mocked(api.setupTools).mockResolvedValue({ os: "windows", git: { path: null, needs_restart: true }, npm: absent, winget: absent });
  fireEvent.click(view.getByRole("button", { name: "Conferir de novo" }));
  expect(await view.findByRole("note", { name: "O Git está instalado, mas o daemon abriu antes dele" })).toBeTruthy();
  expect(view.getByText(/Instale o Node.js antes/)).toBeTruthy();
  expect(view.queryByText(/npm install/)).toBeNull();
});

test("um pedido pronto abre o Delegar preenchido, só leitura, e conclui o assistente", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "codex", openFiles: false }));
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...taskDefaults, id: "t1", agent: "codex", prompt: "x", cwd: app.path } as Task);
  setup({ projects: [app] });
  await openStep("task");
  const view = await wizard();
  expect(await view.findByText("Em app, com o Codex.")).toBeTruthy();
  fireEvent.click(view.getByRole("button", { name: "Delegar: Explicar a arquitetura" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  const prompt = dialog.getByRole("textbox", { name: "Instruções" }) as HTMLTextAreaElement;
  await waitFor(() => expect(prompt.value).toMatch(/^Explique a arquitetura deste repositório/));
  expect(getSetupState().status).toBe("done");
  const send = dialog.getByRole("button", { name: "Delegar" });
  await waitFor(() => expect(send).toHaveProperty("disabled", false));
  fireEvent.click(send);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ agent: "codex", autonomy: "read_only", cwd: "/home/ana/app" });
});

test("a primeira tarefa pode ir por um preset, que chega ao Delegar no campo Preset ou função", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...taskDefaults, id: "t1", agent: "codex", prompt: "x", cwd: app.path } as Task);
  setup({ projects: [app], presets: [reviewer] });
  await openStep("task");
  const view = await wizard();
  await view.findByText("Em app, com o Claude Code.");
  {
    const result = await agent.act({ steps: [{ ref: "Quem faz", action: "setValue", args: ["Preset Revisor (Codex)"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(await view.findByText("Em app, com o preset Revisor (Codex).")).toBeTruthy();
  fireEvent.click(view.getByRole("button", { name: "Delegar: Como testar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  const send = dialog.getByRole("button", { name: "Delegar" });
  await waitFor(() => expect(send).toHaveProperty("disabled", false));
  fireEvent.click(send);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ preset_id: "pr1", agent: "codex", autonomy: "read_only", cwd: "/home/ana/app" });
});

test("depois do assistente, o cartão lista o que ficou pendente e reabre o passo certo", async () => {
  localStorage.setItem("av.setup", JSON.stringify({ status: "done", skipped: ["links"], confirmed: ["agents", "project", "defaults"] }));
  setup({ projects: [app] });
  const guide = within((await screen.findByRole("heading", { name: "Primeiros passos" })).closest("section")!);
  await waitFor(() => expect(guide.getByText(/Importe os servidores MCP das CLIs/)).toBeTruthy());
  expect(guide.getByText(/Ligue as CLIs ao agent-vision/)).toBeTruthy();
  expect(guide.getByText(/Delegue a primeira tarefa/)).toBeTruthy();
  // Idioma, tema e avisos sempre têm um valor: não viram pendência.
  expect(guide.queryByText(/idioma/i)).toBeNull();
  fireEvent.click(guide.getByRole("button", { name: "Ligar" }));
  await stepTitle("Ligações \\(opcional\\)");
});

test("esconder o guia vale para as próximas aberturas", async () => {
  localStorage.setItem("av.setup", JSON.stringify({ status: "dismissed" }));
  setup();
  const guide = within((await screen.findByRole("heading", { name: "Primeiros passos" })).closest("section")!);
  fireEvent.click(guide.getByRole("button", { name: "Esconder o guia" }));
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Primeiros passos" })).toBeNull());
  expect(getSetupState().cardHidden).toBe(true);
});
