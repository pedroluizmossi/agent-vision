import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type CliLinks, type Connection, type ConnectionCandidate, type ConnectionTestResult, type Preset, type Skill, type SkillCandidate } from "@/api";
import { runAction } from "@/lib/actions";
import { ConnectionDialog } from "@/components/settings/ConnectionDialog";
import { SkillDialog } from "@/components/settings/SkillsPanel";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
}

function setupDaemon() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
  vi.spyOn(api, "connectionUsage").mockResolvedValue({ days: 7, usage: [], running: [] });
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

const now = "2026-11-28T10:00:00Z";
const docs: Connection = {
  name: "docs",
  description: "Documentação interna",
  transport: { kind: "http", url: "https://docs.exemplo.com/mcp" },
  credential: { source: { from: "command", command: ["pass", "show", "docs"] }, target: { to: "bearer" } },
  everywhere: true,
  terminal: true,
  enabled: true,
  created_at: now,
  updated_at: now,
};
const links: CliLinks = {
  av: "/usr/local/bin/av",
  clis: [
    { agent: "claude_code", available: true, linked: false, config: "/home/u/.claude.json", command_found: true, skill: "missing", skill_path: "/h/skills/agent-vision/SKILL.md" },
    { agent: "codex", available: false, linked: false, config: "/home/u/.codex/config.toml", command_found: true, skill: "missing", skill_path: "/h/skills/agent-vision/SKILL.md" },
    { agent: "omp", available: true, linked: true, command: "/usr/local/bin/av mcp", config: "/home/u/.omp/agent/mcp.json", command_found: true, skill: "missing", skill_path: "/h/skills/agent-vision/SKILL.md" },
  ],
};
const ado: ConnectionCandidate = {
  origin: "claude",
  source_name: "ado",
  connection: {
    name: "ado",
    description: "",
    transport: { kind: "stdio", command: ["npx", "-y", "@azure-devops/mcp", "org"] },
    everywhere: false,
    terminal: false,
    enabled: true,
    note: "Importada do claude sem o segredo: defina a credencial (variável do daemon ou comando).",
  },
  warnings: ["o valor de ADO_PAT está escrito na configuração e não foi copiado"],
  exists: false,
};

async function openSection(name: string) {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  if (name === "Conexões" || name === "Skills") fireEvent.click(within(dialog).getByRole("tab", { name: "Extensões" }));
  fireEvent.click(within(dialog).getByRole("tab", { name }));
  return dialog;
}

test("conexões: lista, liga a CLI e importa sem o segredo", async () => {
  setupDaemon();
  const list = vi.spyOn(api, "connections").mockResolvedValue([docs]);
  vi.spyOn(api, "cliLinks").mockResolvedValue(links);
  const link = vi.spyOn(api, "setCliLink").mockResolvedValue({
    ...links,
    clis: links.clis.map((c) => (c.agent === "claude_code" ? { ...c, linked: true } : c)),
  });
  vi.spyOn(api, "connectionCandidates").mockResolvedValue([ado, { ...ado, source_name: "docs-copia", duplicate_of: "docs" }]);
  const create = vi.spyOn(api, "createConnection").mockImplementation(async (input) => ({ ...input, created_at: now, updated_at: now }));
  const dialog = await openSection("Conexões");

  const card = await within(dialog).findByRole("listitem", { name: "docs" });
  expect(within(card).getByText("toda tarefa")).toBeTruthy();
  expect(within(card).getByText("https://docs.exemplo.com/mcp")).toBeTruthy();

  // A CLI que falta não liga; a que existe liga pelo daemon.
  expect(within(dialog).getByRole("button", { name: "Ligar Codex" })).toHaveProperty("disabled", true);
  await within(dialog).findByRole("button", { name: "Ligar Claude Code" });
  const result = await agent.act({ steps: [{ ref: "Ligar Claude Code", action: "press" }] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(link).toHaveBeenCalledWith("claude_code", true, undefined));
  expect(await within(dialog).findByRole("button", { name: "Desligar Claude Code" })).toBeTruthy();

  fireEvent.click(within(dialog).getByRole("button", { name: "Importar das CLIs" }));
  const importing = await screen.findByRole("dialog", { name: "Importar das CLIs" });
  expect((await within(importing).findAllByText(/ADO_PAT/)).length).toBeGreaterThan(0);
  // O mesmo servidor que já existe não é importado de novo.
  expect(within(importing).getByRole("checkbox", { name: "docs-copia" })).toHaveProperty("disabled", true);
  fireEvent.click(within(importing).getByRole("checkbox", { name: "ado" }));
  list.mockResolvedValue([docs, { ...ado.connection, created_at: now, updated_at: now }]);
  fireEvent.click(within(importing).getByRole("button", { name: "Importar 1" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0][0].transport).toEqual(ado.connection.transport);
  const imported = await within(dialog).findByRole("listitem", { name: "ado" });
  expect(within(imported).getByText(/sem o segredo/)).toBeTruthy();
});

test("conexão nova: testa, escolhe a ferramenta de leitura e salva com credencial por comando", async () => {
  setupDaemon();
  vi.spyOn(api, "connections").mockResolvedValue([]);
  vi.spyOn(api, "cliLinks").mockResolvedValue(links);
  const test = vi.spyOn(api, "testConnection").mockResolvedValue({
    ok: true,
    tools: [
      { name: "buscar", read_only_hint: true, read_only: true, offered: true },
      { name: "criar", read_only_hint: false, read_only: false, offered: true },
    ],
  });
  const create = vi.spyOn(api, "createConnection").mockImplementation(async (input) => ({ ...input, created_at: now, updated_at: now }));
  const dialog = await openSection("Conexões");
  fireEvent.click(await within(dialog).findByRole("button", { name: "Nova conexão" }));
  const form = await screen.findByRole("dialog", { name: "Nova conexão" });

  fireEvent.input(within(form).getByRole("textbox", { name: "Nome" }), { target: { value: "jira" } });
  fireEvent.input(within(form).getByRole("textbox", { name: "URL" }), { target: { value: "https://jira.exemplo.com/mcp" } });
  fireEvent.click(within(form).getByRole("radio", { name: "Comando" }));
  fireEvent.input(await within(form).findByRole("textbox", { name: "Comando que imprime o segredo" }), { target: { value: "pass show jira" } });
  fireEvent.click(within(form).getByRole("button", { name: "Testar" }));
  await waitFor(() => expect(test).toHaveBeenCalled());
  const readCriar = await within(form).findByRole("checkbox", { name: "Só lê: criar" });
  expect(readCriar.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(within(form).getByRole("checkbox", { name: "Oferecer: criar" }));
  // A última oferecida não desmarca: lista vazia quer dizer "todas" e ligaria tudo de novo.
  const buscar = within(form).getByRole("checkbox", { name: "Oferecer: buscar" });
  expect(buscar.getAttribute("aria-checked")).toBe("true");
  expect(buscar.getAttribute("aria-disabled") === "true" || buscar.hasAttribute("disabled") || buscar.hasAttribute("data-disabled")).toBe(true);
  fireEvent.click(buscar);
  expect(within(form).getByRole("checkbox", { name: "Oferecer: criar" }).getAttribute("aria-checked")).toBe("false");
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));

  await waitFor(() => expect(create).toHaveBeenCalled());
  const input = create.mock.calls[0][0];
  expect(input.name).toBe("jira");
  expect(input.credential).toEqual({ source: { from: "command", command: ["pass", "show", "jira"] }, target: { to: "bearer" } });
  expect(input.tools).toEqual(["buscar"]);
});

const revisar: Skill = { name: "revisar", description: "Revisa o diff.", everywhere: false, terminal: false };
const fromClaude = { origin: "claude", place: "user" as const, path: "/home/u/.claude/skills/deploy", hash: "h1", imported_at: now };
const candidate = (over: Partial<SkillCandidate>): SkillCandidate => ({
  origin: "claude", place: "user", name: "deploy", description: "Faz o deploy.", path: "/home/u/.claude/skills/deploy", files: 0,
  hash: "h1", status: "new", ...over,
});

test("skills: separadas por provider, liga no terminal e importa sem repetir", async () => {
  setupDaemon();
  vi.spyOn(api, "skills").mockResolvedValue([revisar, { ...revisar, name: "humanizer", source: { ...fromClaude, path: "/home/u/.claude/skills/humanizer" } }]);
  const update = vi.spyOn(api, "updateSkill").mockResolvedValue({ ...revisar, terminal: true });
  vi.spyOn(api, "skillCandidates").mockResolvedValue([
    candidate({}),
    candidate({ origin: "agents", path: "/home/u/.agents/skills/deploy" }),
    candidate({
      origin: "agents", name: "humanizer", path: "/home/u/.agents/skills/humanizer", hash: "h9", status: "same",
      library_source: { ...fromClaude, path: "/home/u/.claude/skills/humanizer", hash: "h9" },
    }),
  ]);
  const imported = vi.spyOn(api, "importSkill").mockResolvedValue({ name: "deploy", description: "Faz o deploy.", everywhere: false, terminal: false });
  const dialog = await openSection("Skills");

  // A lista é separada pela origem: a importada do Claude Code e a criada aqui ficam em grupos diferentes.
  const claude = await within(dialog).findByRole("region", { name: /Claude Code/ });
  expect(within(claude).getByRole("listitem", { name: "humanizer" })).toBeTruthy();
  const local = within(dialog).getByRole("region", { name: /Criadas no agent-vision/ });
  const card = within(local).getByRole("listitem", { name: "revisar" });
  fireEvent.click(within(card).getByRole("switch", { name: "revisar no terminal" }));
  await waitFor(() => expect(update).toHaveBeenCalledWith("revisar", { rename: undefined, content: undefined, everywhere: undefined, terminal: true }));

  fireEvent.click(within(dialog).getByRole("button", { name: "Importar das CLIs" }));
  const importing = await screen.findByRole("dialog", { name: "Importar skills das CLIs" });
  const shared = await within(importing).findByRole("region", { name: /Pasta compartilhada/ });
  // A que já veio de outro provider aparece marcada, e não dá para importar de novo.
  expect(within(shared).getByText("Já importada de Claude Code, idêntica")).toBeTruthy();
  expect(within(shared).getByRole("checkbox", { name: "humanizer (Pasta compartilhada (~/.agents))" }).getAttribute("aria-disabled")).toBe("true");
  expect(within(shared).getByText("Também em: Claude Code (idêntica)")).toBeTruthy();

  // A mesma skill em dois providers: escolher as duas é recusado.
  fireEvent.click(within(importing).getByRole("checkbox", { name: "deploy (Claude Code)" }));
  fireEvent.click(within(shared).getByRole("checkbox", { name: "deploy (Pasta compartilhada (~/.agents))" }));
  expect(await within(importing).findByRole("alert")).toHaveProperty("textContent", expect.stringContaining("mesmo nome: deploy"));
  expect(within(importing).getByRole("button", { name: "Importar 2" }).hasAttribute("disabled")).toBe(true);
  fireEvent.click(within(shared).getByRole("checkbox", { name: "deploy (Pasta compartilhada (~/.agents))" }));
  fireEvent.click(within(importing).getByRole("button", { name: "Importar 1" }));
  await waitFor(() => expect(imported).toHaveBeenCalledWith("claude", "deploy", { path: "/home/u/.claude/skills/deploy", target: undefined }));
});

test("skill importada: atualiza da CLI, mostra onde é usada e confirma a exclusão", async () => {
  setupDaemon();
  const deploy: Skill = { ...revisar, name: "deploy", source: fromClaude, edited: true, upstream: "changed", presets: ["Revisor"], projects: ["site"], workspaces: ["Loja"] };
  vi.spyOn(api, "skills").mockResolvedValue([deploy]);
  const imported = vi.spyOn(api, "importSkill").mockResolvedValue(deploy);
  const remove = vi.spyOn(api, "deleteSkill").mockResolvedValue();
  const dialog = await openSection("Skills");

  const card = await within(dialog).findByRole("listitem", { name: "deploy" });
  expect(within(card).getByText("editada")).toBeTruthy();
  expect(within(card).getByText("Presets: Revisor · Projetos: site · Espaços: Loja")).toBeTruthy();
  expect(within(card).getByText("Versão nova em Claude Code")).toBeTruthy();
  // Editada na biblioteca: atualizar pede confirmação antes de trocar.
  fireEvent.click(within(card).getByRole("button", { name: "Atualizar" }));
  expect(imported).not.toHaveBeenCalled();
  fireEvent.click(within(card).getByRole("button", { name: "Atualizar e perder suas edições" }));
  await waitFor(() => expect(imported).toHaveBeenCalledWith("claude", "deploy", { path: fromClaude.path, target: "deploy" }));

  fireEvent.click(within(card).getByRole("button", { name: "Apagar deploy" }));
  const confirm = await screen.findByRole("alertdialog", { name: "Apagar deploy?" });
  expect(within(confirm).getByText("Apagar também a tira de: Revisor, site, Loja.")).toBeTruthy();
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog", { name: "Apagar deploy?" })).toBeNull());
  expect(remove).not.toHaveBeenCalled();
});

test("editor da skill: avisa do cabeçalho, renomeia e grava outro arquivo", async () => {
  setupDaemon();
  const skill: Skill = { ...revisar, files: ["refs/guia.md"] };
  vi.spyOn(api, "skills").mockResolvedValue([skill]);
  vi.spyOn(api, "skill").mockResolvedValue({ skill, content: "---\nname: outra\n---\ncorpo" });
  vi.spyOn(api, "skillFile").mockResolvedValue({ path: "refs/guia.md", content: "guia" });
  const saveFile = vi.spyOn(api, "saveSkillFile").mockResolvedValue();
  const update = vi.spyOn(api, "updateSkill").mockResolvedValue({ ...skill, name: "revisar-pr" });
  const dialog = await openSection("Skills");

  fireEvent.click(await within(dialog).findByRole("button", { name: "Editar revisar" }));
  const editor = await screen.findByRole("dialog", { name: "Skill revisar" });
  const warnings = await within(editor).findByRole("list", { name: "Avisos do cabeçalho" });
  expect(within(warnings).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
    "Sem description: é por ela que o agent decide quando usar a skill.",
    "O name do cabeçalho (outra) é diferente do nome da pasta (revisar); o agent-vision usa o da pasta.",
  ]);

  fireEvent.click(within(editor).getByRole("combobox", { name: "Arquivo" }));
  fireEvent.click(await screen.findByRole("option", { name: "refs/guia.md" }));
  const text = await within(editor).findByRole("textbox", { name: "refs/guia.md" });
  await waitFor(() => expect((text as HTMLTextAreaElement).value).toBe("guia"));
  fireEvent.input(text, { target: { value: "guia nova" } });
  fireEvent.input(within(editor).getByRole("textbox", { name: "Nome" }), { target: { value: "revisar-pr" } });
  fireEvent.click(within(editor).getByRole("button", { name: "Salvar" }));

  await waitFor(() => expect(update).toHaveBeenCalledWith("revisar", { rename: "revisar-pr", content: undefined, everywhere: undefined, terminal: undefined }));
  expect(saveFile).toHaveBeenCalledWith("revisar", "refs/guia.md", "guia nova");
  expect(saveFile.mock.invocationCallOrder[0]).toBeLessThan(update.mock.invocationCallOrder[0]);
});

const reviewer: Preset = {
  id: "rev", name: "Revisor", description: "", agent: "claude_code", model: null, effort: null, autonomy: "read_only",
  isolated: false, instructions: "", delegates_to: [],
  created_at: now, updated_at: now,
};

test("o preset escolhe conexões e skills pelo nome", async () => {
  setupDaemon();
  vi.spyOn(api, "presets").mockResolvedValue([reviewer]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "presetUsage").mockResolvedValue([]);
  vi.spyOn(api, "connections").mockResolvedValue([docs]);
  vi.spyOn(api, "skills").mockResolvedValue([revisar]);
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([]);
  renderApp();

  await screen.findByRole("navigation", { name: "Navegação principal" });
  runAction("tasks.presets");
  await screen.findByRole("heading", { level: 1, name: "Agents" });
  const dialog = within(document.body);
  const connections = within(await dialog.findByRole("group", { name: "Conexões" }));
  fireEvent.click(await connections.findByRole("checkbox", { name: /docs/ }));
  const skills = within(dialog.getByRole("group", { name: "Skills" }));
  fireEvent.click(await skills.findByRole("checkbox", { name: /revisar/ }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][1]).toMatchObject({ connections: ["docs"], skills: ["revisar"] });
});

const toolUsage = {
  calls: 0, errors: 0, failures: [], avg_ms: 0, max_ms: 0, waits: false, avg_catalog_ms: 0, avg_bytes: null, max_bytes: null, cut_calls: 0, last_at: now, terminal_calls: 0,
};

test("a conexão mostra quem a usa, no cartão e ao apagar", async () => {
  setupDaemon();
  vi.spyOn(api, "connections").mockResolvedValue([docs]);
  vi.spyOn(api, "cliLinks").mockResolvedValue(links);
  vi.spyOn(api, "presets").mockResolvedValue([{ ...reviewer, connections: ["docs"] }]);
  vi.spyOn(api, "workspaces").mockResolvedValue([{
    id: "w1", name: "Loja", instructions: "", defaults: {}, connections: ["docs"], skills: [], paused: false, projects: [], shared_folders: false, primary_for: [], revision: 0,
  }]);
  const dialog = await openSection("Conexões");
  const card = await within(dialog).findByRole("listitem", { name: "docs" });
  expect(await within(card).findByText(`Presets: ${reviewer.name} · Espaços: Loja`)).toBeTruthy();
  fireEvent.click(within(card).getByRole("button", { name: "Apagar docs" }));
  const confirm = await screen.findByRole("alertdialog", { name: "Apagar docs?" });
  expect(within(confirm).getByText(`Apagar também a tira de: ${reviewer.name}, Loja.`)).toBeTruthy();
});

test("o uso das conexões mostra as chamadas vindas do terminal e a última chamada", async () => {
  setupDaemon();
  vi.spyOn(api, "connections").mockResolvedValue([docs]);
  vi.spyOn(api, "cliLinks").mockResolvedValue(links);
  vi.spyOn(api, "connectionUsage").mockResolvedValue({
    days: 7,
    running: [],
    usage: [
      { ...toolUsage, source: "mcp:docs", tool: "search", calls: 12, errors: 1, failures: [{ outcome: "canceled", calls: 1 }], avg_ms: 340, max_ms: 9100, avg_bytes: 2048, max_bytes: 4096, terminal_calls: 5 },
      { ...toolUsage, source: "orchestration", tool: "wait", calls: 3, avg_ms: 60_000, waits: true },
      { ...toolUsage, source: "unknown", tool: "", calls: 2, errors: 2, failures: [{ outcome: "unknown", calls: 2 }] },
    ],
  });
  const dialog = await openSection("Conexões");

  fireEvent.click(await within(dialog).findByText("Uso das ferramentas nos últimos 7 dias"));
  const row = within(within(dialog).getByText("mcp:docs · search").closest("tr")!);
  expect(row.getByText("desistência (1)")).toBeTruthy();
  expect(row.getByText(/^2(,0)? kB$/)).toBeTruthy();
  expect(within(dialog).queryByText(/orchestration/)).toBeNull();
  expect(row.getByText("12")).toBeTruthy();
  expect(row.getByText("5")).toBeTruthy();
  expect(within(dialog).getByRole("columnheader", { name: "Do terminal" })).toBeTruthy();
  expect(within(dialog).getByRole("columnheader", { name: "Última chamada" })).toBeTruthy();

  // As do próprio agent-vision ficam à parte, e a espera não aparece como lentidão.
  fireEvent.click(within(dialog).getByRole("radio", { name: "Do agent-vision" }));
  const wait = within((await within(dialog).findByText("orchestration · wait")).closest("tr")!);
  expect(wait.getByText("espera de propósito")).toBeTruthy();
  expect(wait.queryByText("60.000")).toBeNull();
  expect(within(dialog).getByText("Ferramenta que o agent não tem")).toBeTruthy();
});

test("MCP e skill da CLI aparecem na página do agent, só os dele, com instalar e atualizar", async () => {
  setupDaemon();
  const [claude, codex] = links.clis;
  const state: CliLinks = {
    ...links,
    clis: [
      { ...claude, linked: true, command: "/x/av mcp", command_found: false, skill: "outdated" },
      { ...codex, available: true, linked: true, skill: "foreign" },
    ],
  };
  vi.spyOn(api, "cliLinks").mockResolvedValue(state);
  vi.spyOn(api, "system").mockResolvedValue({
    version: "0.7.0", addr: "127.0.0.1:7317", pid: 1, started_at: now, db_path: "/d/av.db", worktrees: "/d/wt", executable: "/x/av",
    mcp_url: null, editor: null,
    limits: { max_depth: 2, max_active: 4, max_tree_tasks: 50, prune_days: null, retry_delay_secs: 10, max_running: null, resume_interrupted: false },
  } as never);
  const update = vi.spyOn(api, "setCliSkill")
    .mockRejectedValueOnce(new Error("sem permissão na pasta"))
    .mockResolvedValue({ ...state, clis: [{ ...state.clis[0], skill: "current" }, state.clis[1]] });
  const relink = vi.spyOn(api, "setCliLink").mockResolvedValue(state);
  const dialog = await openSection("CLIs");
  fireEvent.click(within(dialog).getByRole("tab", { name: "Codex" }));
  // A editada pelo usuário mostra o estado e não oferece mexer.
  const second = within(await within(dialog).findByRole("listitem", { name: "Codex" }));
  fireEvent.click(second.getByRole("button", { name: "Detalhes da ligação: Codex" }));
  expect(await second.findByText(/não é alterada/)).toBeTruthy();
  expect(second.queryByRole("button", { name: /skill/ })).toBeNull();

  fireEvent.click(within(dialog).getByRole("tab", { name: "Claude Code" }));
  const first = within(await within(dialog).findByRole("listitem", { name: "Claude Code" }));
  // O resumo diz o problema e traz só o botão que o resolve; o resto fica nos detalhes.
  expect(first.getByText("A ligação está quebrada")).toBeTruthy();
  expect(first.getByRole("button", { name: "Corrigir Claude Code" })).toBeTruthy();
  expect(first.queryByRole("button", { name: "Atualizar skill no Claude Code" })).toBeNull();
  fireEvent.click(first.getByRole("button", { name: "Detalhes da ligação: Claude Code" }));
  expect(await first.findByText("ligada, mas o programa não foi encontrado")).toBeTruthy();
  expect(first.getAllByRole("button", { name: "Corrigir Claude Code" })).toHaveLength(1);
  expect(first.getByText("desatualizada")).toBeTruthy();
  expect(within(dialog).queryByRole("listitem", { name: "Codex" })).toBeNull();

  fireEvent.click(first.getByRole("button", { name: "Atualizar skill no Claude Code" }));
  expect((await within(dialog).findByText("sem permissão na pasta")).getAttribute("role")).toBe("alert");
  fireEvent.click(first.getByRole("button", { name: "Atualizar skill no Claude Code" }));
  expect(await first.findByRole("button", { name: "Tirar skill do Claude Code" })).toBeTruthy();
  expect(update).toHaveBeenLastCalledWith("claude_code", true, undefined);
  {
    const result = await agent.act({ steps: [{ ref: "Corrigir Claude Code", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(relink).toHaveBeenCalledWith("claude_code", true, undefined));
});

test("os eventos de sessão são habilitados por CLI", async () => {
  setupDaemon();
  const configured = { ...links, clis: links.clis.map((cli) => ({ ...cli, available: true, session_hooks: false })) };
  vi.spyOn(api, "cliLinks").mockResolvedValue(configured);
  const setHooks = vi.spyOn(api, "setCliSessionHooks").mockResolvedValue({
    ...configured, clis: configured.clis.map((cli) => ({ ...cli, session_hooks: cli.agent === "omp" })),
  });
  const dialog = await openSection("Conexões");
  await within(dialog).findByRole("button", { name: "Ativar eventos de sessão do Oh My Pi" });
  const result = await agent.act({ steps: [{ ref: "Ativar eventos de sessão do Oh My Pi", action: "press" }] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(setHooks).toHaveBeenCalledWith("omp", true, undefined));
  expect(await within(dialog).findByRole("button", { name: "Desativar eventos de sessão do Oh My Pi" })).toBeTruthy();
  expect(within(dialog).getByRole("button", { name: "Ativar eventos de sessão do Codex" })).toBeTruthy();
});

test("cada conta do Claude Code aparece à parte e liga na própria conta", async () => {
  setupDaemon();
  const [claude, codex, omp] = links.clis;
  const main = { ...claude, account: "claude", linked: true, command: "/usr/local/bin/av mcp", skill: "current" as const, session_hooks: true };
  const work = { ...claude, account: "claude-work", config: "/home/u/.claude-work/.claude.json", session_hooks: false };
  const state: CliLinks = { ...links, clis: [main, work, codex, omp] };
  vi.spyOn(api, "cliLinks").mockResolvedValue(state);
  const link = vi.spyOn(api, "setCliLink").mockResolvedValue({ ...state, clis: [main, { ...work, linked: true }, codex, omp] });
  const setHooks = vi.spyOn(api, "setCliSessionHooks").mockResolvedValue(state);
  const dialog = await openSection("Conexões");

  // Com mais de uma conta, o daemon manda o nome de cada uma, também o da principal.
  const first = within(await within(dialog).findByRole("listitem", { name: "Claude Code (claude)" }));
  expect(first.getByRole("button", { name: "Desligar Claude Code (claude)" })).toBeTruthy();
  const second = within(within(dialog).getByRole("listitem", { name: "Claude Code (claude-work)" }));
  fireEvent.click(second.getByRole("button", { name: "Ativar eventos de sessão do Claude Code (claude-work)" }));
  await waitFor(() => expect(setHooks).toHaveBeenCalledWith("claude_code", true, "claude-work"));
  const result = await agent.act({ steps: [{ ref: "Ligar Claude Code (claude-work)", action: "press" }] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(link).toHaveBeenCalledWith("claude_code", true, "claude-work"));
  expect(await second.findByRole("button", { name: "Desligar Claude Code (claude-work)" })).toBeTruthy();
  expect(first.getByRole("button", { name: "Desligar Claude Code (claude)" })).toBeTruthy();
});

test("ferramenta que o servidor não tem mais não conta: liberar uma não libera todas", async () => {
  setupDaemon();
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "testConnection").mockResolvedValue({
    ok: true,
    tools: [
      { name: "ler", read_only_hint: true, read_only: true, offered: false },
      { name: "apagar", read_only_hint: false, read_only: false, offered: false },
    ],
  });
  const update = vi.spyOn(api, "updateConnection").mockResolvedValue(docs);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ConnectionDialog open onClose={() => {}} editing={{ ...docs, tools: ["antiga"] }} /></QueryClientProvider>);
  fireEvent.click(screen.getByRole("button", { name: "Testar" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "Oferecer: ler" }));
  expect(screen.getByRole("checkbox", { name: "Oferecer: apagar" }).getAttribute("aria-checked")).toBe("false");
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0]).toEqual([docs.name, expect.objectContaining({ tools: ["ler"] })]);
});

test("arquivo de skill que não abre fica desligado e não entra no salvar", async () => {
  await i18n.changeLanguage("pt-BR");
  const skill: Skill = { ...revisar, files: ["logo.png"] };
  vi.spyOn(api, "skill").mockResolvedValue({ skill, content: "---\nname: revisar\ndescription: Revisa.\n---\ncorpo" });
  vi.spyOn(api, "skillFile").mockRejectedValue(new Error("logo.png não é um arquivo de texto"));
  const saveFile = vi.spyOn(api, "saveSkillFile").mockResolvedValue();
  const update = vi.spyOn(api, "updateSkill").mockResolvedValue(skill);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><SkillDialog open name="revisar" onClose={() => {}} /></QueryClientProvider>);
  const content = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "SKILL.md" });
  await waitFor(() => expect(content.value).toContain("corpo"));
  fireEvent.input(content, { target: { value: `${content.value} novo` } });

  fireEvent.click(screen.getByRole("combobox", { name: "Arquivo" }));
  fireEvent.click(await screen.findByRole("option", { name: "logo.png" }));
  expect((await screen.findByRole("alert")).textContent).toContain("não é um arquivo de texto");
  const file = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "logo.png" });
  expect(file.disabled).toBe(true);
  fireEvent.input(file, { target: { value: "por engano" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(saveFile).not.toHaveBeenCalled();
});

test("SKILL.md que não abre mostra o motivo e não deixa salvar por cima", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "skill").mockRejectedValue(new Error("o SKILL.md passa do limite"));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><SkillDialog open name="revisar" onClose={() => {}} /></QueryClientProvider>);
  expect((await screen.findByRole("alert")).textContent).toContain("passa do limite");
  const content = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "SKILL.md" });
  expect(content.disabled).toBe(true);
  fireEvent.input(content, { target: { value: "por engano" } });
  expect(screen.getByRole("button", { name: "Salvar" })).toHaveProperty("disabled", true);
});

test("uma importação que falha em parte deixa no botão só o que falta", async () => {
  setupDaemon();
  const list = vi.spyOn(api, "connections").mockResolvedValue([]);
  vi.spyOn(api, "cliLinks").mockResolvedValue(links);
  const second = { ...ado, source_name: "jira", connection: { ...ado.connection, name: "jira" } };
  vi.spyOn(api, "connectionCandidates").mockResolvedValue([ado, second]);
  vi.spyOn(api, "createConnection").mockImplementation(async (input) => {
    if (input.name === "jira") throw new Error("recusada");
    list.mockResolvedValue([{ ...input, created_at: now, updated_at: now }]);
    return { ...input, created_at: now, updated_at: now };
  });
  const dialog = await openSection("Conexões");
  fireEvent.click(await within(dialog).findByRole("button", { name: "Importar das CLIs" }));
  const importing = within(await screen.findByRole("dialog", { name: "Importar das CLIs" }));
  fireEvent.click(await importing.findByRole("checkbox", { name: "ado" }));
  fireEvent.click(importing.getByRole("checkbox", { name: "jira" }));
  fireEvent.click(importing.getByRole("button", { name: "Importar 2" }));
  expect(await importing.findByText("jira: recusada")).toBeTruthy();
  expect(await importing.findByRole("button", { name: "Importar 1" })).toBeTruthy();
});

test("mudar o endereço esconde as ferramentas do servidor testado antes", async () => {
  await i18n.changeLanguage("pt-BR");
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "testConnection").mockResolvedValue({ ok: true, tools: [{ name: "buscar", description: "", read_only_hint: true }] } as Awaited<ReturnType<typeof api.testConnection>>);
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><ConnectionDialog open editing={{ ...docs, credential: null }} onClose={() => {}} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Testar" }));
  expect(await screen.findByText("buscar")).toBeTruthy();
  fireEvent.change(screen.getByDisplayValue("https://docs.exemplo.com/mcp"), { target: { value: "https://outro.exemplo.com/mcp" } });
  expect(screen.queryByText("buscar")).toBeNull();
});

test("com muitas skills, a busca acha pelo nome ou pela descrição", async () => {
  setupDaemon();
  const names = ["a", "b", "c", "d", "e", "f", "g", "revisar"];
  vi.spyOn(api, "skills").mockResolvedValue(names.map((name) => ({ name, description: name === "g" ? "Migra o banco" : "", everywhere: false, terminal: false } as Skill)));
  const dialog = within(await openSection("Skills"));
  const search = await dialog.findByRole("searchbox", { name: "Buscar skill por nome ou descrição" });
  fireEvent.change(search, { target: { value: "banco migra" } });
  await waitFor(() => expect(dialog.queryByRole("listitem", { name: "revisar" })).toBeNull());
  expect(dialog.getByRole("listitem", { name: "g" })).toBeTruthy();
  fireEvent.change(search, { target: { value: "nada disso" } });
  expect(await dialog.findByText("Nenhuma skill combina com isso.")).toBeTruthy();
});

test("conexão: o teste do servidor de antes não lista as ferramentas sob o endereço novo", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  let finish!: (result: ConnectionTestResult) => void;
  const run = vi.spyOn(api, "testConnection").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <ConnectionDialog open editing={docs} onClose={() => {}} />
  </QueryClientProvider>);
  const form = await screen.findByRole("dialog", { name: "Conexão docs" });
  fireEvent.click(within(form).getByRole("button", { name: "Testar" }));
  await waitFor(() => expect(run).toHaveBeenCalled());
  // O servidor demora a subir, e o usuário troca o endereço nesse meio-tempo.
  fireEvent.input(within(form).getByRole("textbox", { name: "URL" }), { target: { value: "https://outro.exemplo.com/mcp" } });
  await act(async () => finish({ ok: true, tools: [{ name: "antiga", read_only_hint: true, read_only: true, offered: true }] }));
  await waitFor(() => expect(within(form).getByRole("button", { name: "Testar" })).toHaveProperty("disabled", false));
  expect(within(form).queryByRole("checkbox", { name: "Oferecer: antiga" })).toBeNull();
});

test("skills: depois de uma falha no meio, a que já entrou sai da escolha em vez de ficar marcada e travada", async () => {
  setupDaemon();
  vi.spyOn(api, "skills").mockResolvedValue([revisar]);
  const lint = candidate({ name: "lint", path: "/home/u/.claude/skills/lint", hash: "h2" });
  let deployed = false;
  vi.spyOn(api, "skillCandidates").mockImplementation(async () => [candidate(deployed ? { status: "same" } : {}), lint]);
  const imported = vi.spyOn(api, "importSkill").mockImplementation(async (_origin, name) => {
    if (name === "lint") throw new Error("SKILL.md sem descrição");
    deployed = true;
    return { ...revisar, name };
  });
  const dialog = await openSection("Skills");
  fireEvent.click(await within(dialog).findByRole("button", { name: "Importar das CLIs" }));
  const importing = await screen.findByRole("dialog", { name: "Importar skills das CLIs" });
  const box = async (name: string) => await within(importing).findByRole("checkbox", { name: `${name} (Claude Code)` });
  fireEvent.click(await box("deploy"));
  fireEvent.click(await box("lint"));
  fireEvent.click(within(importing).getByRole("button", { name: "Importar 2" }));

  expect(await within(importing).findByText("lint: SKILL.md sem descrição")).toBeTruthy();
  await within(importing).findByRole("button", { name: "Importar 1" });
  expect((await box("deploy")).getAttribute("aria-checked")).toBe("false");
  imported.mockClear();
  fireEvent.click(within(importing).getByRole("button", { name: "Importar 1" }));
  await waitFor(() => expect(imported).toHaveBeenCalledTimes(1));
  expect(imported.mock.calls[0]![1]).toBe("lint");
});
