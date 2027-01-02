import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { type Diagnostics, ApiError, api, type Problem, type SubtaskLimits } from "@/api";
import { systemInfoDefaults } from "@/test/fixtures";
import { renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

afterEach(resetSettingsTest);

const systemTools = {
  integrations: [
    { provider: "github" as const, name: "GitHub", login: "gh auth login", binary: "gh", requested: "gh", source: "path" as const, env_var: "AV_GH_BIN", path: "/usr/bin/gh", version: "2.63.0", account: "ana", error: null, optional: false },
    {
      provider: "azure_devops" as const, name: "Azure DevOps", login: "az login", binary: "az", requested: "az", source: "path" as const, env_var: "AV_AZ_BIN", path: "/usr/bin/az", version: "2.67.0", account: null,
      error: "Please run 'az login' to setup account.", optional: false,
    },
    { provider: "ai-memory" as const, name: "ai-memory", login: "ai-memory setup", binary: "ai-memory", requested: "ai-memory", source: "path" as const, env_var: "AV_AI_MEMORY_BIN", path: null, version: null, account: null, error: "não instalado", optional: true },
  ],
  editor: { command: "code", path: null, requested: "code", source: "path" as const, env_var: "AV_EDITOR" },
};

const systemAgents = [
  { kind: "claude_code" as const, label: "Claude Code", binary: "claude", requested: "claude", source: "path" as const, env_var: "AV_CLAUDE_BIN", path: "/bin/claude", available: true },
  { kind: "omp" as const, label: "Oh My Pi", binary: "omp", requested: "omp", source: "user_install" as const, env_var: "AV_OMP_BIN", path: "C:/Users/ana/AppData/Roaming/npm/omp.cmd", available: true },
  { kind: "codex" as const, label: "Codex", binary: "codex", requested: "/opt/sem-codex/codex", source: "env" as const, env_var: "AV_CODEX_BIN", path: null, available: false },
];

const systemHealth = {
  ok: true, version: "0.1.0", uptime_secs: 7200, tasks: { running: 2, queued: 1, processes: 3 },
  subscribers: 2, bus_lagged: 0, db_bytes: 3_000_000, terminals: 1, services: 2, unknown_lines: 0,
};

const report = (...problems: Partial<Problem>[]) =>
  ({ problems: problems.map((p) => ({ id: p.kind, severity: "warning", text: "", remedies: [], ...p }) as Problem), checked_at: "2026-12-31T00:00:00Z" });

/** Abre a aba Sistema; devolve o diálogo e um leitor do valor de uma linha pelo rótulo. */

async function openSystem() {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Sistema" }));
  const value = async (label: string) => {
    const dt = await within(dialog).findByText(label, { selector: "dt" });
    const dd = dt.nextElementSibling as HTMLElement;
    return (dd.querySelector("[data-system-value]") ?? dd).textContent?.replace(/\s/g, " ");
  };
  const group = (name: string) => within(dialog).getByRole("button", { name: new RegExp(`^${name}`) });
  return { dialog, value, group };
}

test("a aba Sistema resume o daemon, aponta os problemas e organiza os valores por assunto", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "agents").mockResolvedValue(systemAgents);
  const system = vi.spyOn(api, "system").mockResolvedValue({
    ...systemInfoDefaults,
    limits: {
      work_retries: 1, work_corrections: 2, work_timeout_secs: 45, work_fallback_preset: null,
      max_depth: 2, max_active: 4, max_tree_tasks: 50, tree_tasks_window_hours: 24, max_running: 3, retry_delay_secs: 10,
      prune_days: 60, resume_interrupted: true, repo_status_secs: 0,
      live_sessions: 0, live_idle_secs: 600, live_background_secs: 9000, permission_timeout_secs: 1800, bot_runs_per_hour: 10,
    },
    env_set: ["AV_MAX_RUNNING"],
    session_scan_secs: 60,
    session_watch_secs: 3,
    credential_ttl_secs: 0,
    stdio_idle_secs: 600,
    idle_watch_factor: 5,
    schedules_enabled: true,
    benchmarks: { ttl_hours: 24, provider: "artificial-analysis", key_configured: true, cached_models: 3, fetched_at: null, stale: false },
    formats: [
      { agent: "claude_code", source: "stream", lines: 120, unknown_lines: 0, unknown_types: [], last_unknown_at: null },
      {
        agent: "omp", source: "session", lines: 4000, unknown_lines: 497,
        unknown_types: [{ name: "model_usage", count: 497 }], last_unknown_at: "2026-11-24T05:10:00Z",
      },
    ],
  });
  const health = vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  const tools = vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  const problems = vi.spyOn(api, "problems").mockResolvedValue(report(
    { kind: "cli_configured", severity: "error", agent: "codex", name: "Codex", env: "AV_CODEX_BIN", path: "/opt/sem-codex/codex" },
    { kind: "tool_login", provider: "azure_devops", name: "az", remedies: [{ action: "login", command: "az login" }] },
  ));
  const usage = vi.spyOn(api, "resourceUsage").mockResolvedValue({
    daemon: { rss_bytes: 130_000_000, cpu_percent: 0.4 }, services: {}, sampled_at: "2026-11-24T05:10:00Z",
  });
  vi.spyOn(api, "agentVersion").mockResolvedValue({ version: "2.1.0 (Claude Code)" });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  // Só consulta o daemon quando a aba abre; antes, a lista de problemas é a que não abre processo.
  expect(problems).not.toHaveBeenCalledWith(true);
  expect(system).not.toHaveBeenCalled();
  expect(usage).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Sistema" }));
  const value = async (label: string) => {
    const dt = await within(dialog).findByText(label, { selector: "dt" });
    const dd = dt.nextElementSibling as HTMLElement;
    return (dd.querySelector("[data-system-value]") ?? dd).textContent?.replace(/\s/g, " ");
  };
  const group = (name: string) => within(dialog).getByRole("button", { name: new RegExp(`^${name}`) });

  // Resumo no topo.
  await waitFor(() => expect(within(dialog).getAllByRole("status").some((s) => s.textContent === "conectado")).toBe(true));
  expect(await value("Versão")).toBe("0.1.0");
  expect(await value("No ar há")).toBe("2 h");
  expect(await value("Tarefas ativas")).toBe("2 rodando, 1 na fila3 processos de CLI");
  expect(await value("Memória e CPU do daemon")).toBe("130 MB · CPU 0,4%");
  expect(within(dialog).getByText(/^Atualizado às/)).toBeTruthy();

  // "Atenção": o az sem login abre o grupo dele; a CLI com caminho inválido leva à página do agent.
  const attention = await within(dialog).findByRole("list", { name: /^Atenção/ });
  await waitFor(() => expect(attention.textContent).toContain("Codex: AV_CODEX_BIN aponta para /opt/sem-codex/codex, que não existe"));
  expect(attention.textContent).toContain("az está sem login");
  expect(within(attention).getByText("az login")).toBeTruthy();
  expect(within(attention).getByRole("button", { name: "Copiar o comando de login" })).toBeTruthy();
  await waitFor(() => expect(group("Ferramentas externas").getAttribute("aria-expanded")).toBe("true"));

  // gh, az, editor e o ai-memory opcional.
  const list = within(dialog).getByRole("list", { name: "Ferramentas das integrações" });
  const items = within(list).getAllByRole("listitem");
  expect(within(items[0]!).getByRole("img", { name: "funcionando" })).toBeTruthy();
  expect(items[0]!.textContent).toContain("logado como ana");
  expect(within(items[1]!).getByRole("img", { name: "precisa de atenção" })).toBeTruthy();
  expect(within(items[2]!).getByRole("img", { name: "não instalada" })).toBeTruthy();
  expect(within(items[3]!).getByRole("img", { name: "opcional, não instalada" })).toBeTruthy();
  // Conferir só as ferramentas relê a lista de problemas, que as usa.
  const reads = problems.mock.calls.length;
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar de novo" }));
  await waitFor(() => expect(tools).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(problems.mock.calls.length).toBeGreaterThan(reads));
  expect(problems.mock.calls.filter(([check]) => check)).toHaveLength(1);

  // Os grupos abrem pelo teclado: o gatilho é um botão nativo no Tab (Enter e Espaço o ativam), com
  // aria-expanded e aria-controls. O jsdom não converte a tecla em clique, então a ativação vai direto.
  const orchestration = group("Orquestração e fila");
  expect(orchestration.tagName).toBe("BUTTON");
  expect(orchestration.tabIndex).toBe(0);
  expect(orchestration.getAttribute("aria-expanded")).toBe("false");
  orchestration.focus();
  expect(document.activeElement).toBe(orchestration);
  fireEvent.click(orchestration);
  await waitFor(() => expect(orchestration.getAttribute("aria-expanded")).toBe("true"));
  expect(document.getElementById(orchestration.getAttribute("aria-controls")!)).toBeTruthy();
  expect(await value("Servidor MCP")).toBe("http://127.0.0.1:7317/mcp");
  expect(await value("Tarefas ao mesmo tempo por projeto (fila)")).toBe("3");
  // Cada linha diz a variável e se é o padrão.
  const running = within(dialog).getByText("Tarefas ao mesmo tempo por projeto (fila)", { selector: "dt" }).nextElementSibling!;
  expect(running.textContent).toContain("AV_MAX_RUNNING");
  expect(running.textContent).toContain("definida no ambiente");
  const depth = within(dialog).getByText("Níveis de subtarefas", { selector: "dt" }).nextElementSibling!;
  expect(depth.textContent).toContain("padrão");
  expect(within(depth as HTMLElement).getByRole("link", { name: "Ajuda: Níveis de subtarefas" })).toBeTruthy();
  // Supervisão do plano e a janela do limite de subtarefas.
  expect(await value("Repetições por item")).toBe("1");
  expect(await value("Correções por item")).toBe("2");
  expect(await value("Preset alternativo")).toBe("desligado");
  expect(await value("Janela do limite de subtarefas")).toBe("últimas 24 horas");
  expect(await value("Espera antes de uma tentativa automática")).toBe("10 s × o número da tentativa");

  // Sessão viva desligada: os prazos dela somem; durações saem como duração.
  fireEvent.click(group("Sessões e permissões"));
  expect(await value("Sessões vivas das CLIs")).toBe("desligada: um processo por turno");
  expect(within(dialog).queryByText("Fechar a sessão viva ociosa depois de", { selector: "dt" })).toBeNull();
  expect(await value("Negar o pedido de permissão sem resposta depois de")).toBe("30 min");
  expect(await value("Indexação das sessões locais")).toBe("a cada 1 min");
  expect(await value("Atualização ao vivo das sessões recentes")).toBe("a cada 3 s");

  // Duração zero: consultar a cada uso, não "a cada 0 s".
  fireEvent.click(group("Conexões e MCP"));
  expect(await value("Credencial de comando ou cofre guardada por")).toBe("Consultar a cada uso");
  expect(await value("Conexão stdio ociosa fechada depois de")).toBe("10 min");
  fireEvent.click(group("Automações e agendamentos"));
  expect(await value("Cache do estado dos repositórios")).toBe("Consultar a cada uso");
  expect(await value("Relógio dos agendamentos")).toBe("a cada 15 s");
  expect(await value("Vigias sem ninguém olhando")).toBe("5 vezes mais raras");

  // Benchmarks: a origem da chave, nunca o valor.
  fireEvent.click(group("Benchmarks"));
  const bench = within(dialog).getByText("Benchmarks de modelos", { selector: "dt" }).nextElementSibling!;
  expect(bench.textContent).toContain("Chave salva no cofre");
  expect(bench.textContent).toContain("nunca buscado");

  // Daemon e armazenamento: PID traduzido e copiar caminhos.
  fireEvent.click(group("Daemon e armazenamento"));
  expect(await value("Processo")).toBe("/usr/bin/av · PID 4242");
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Copiar Banco de dados" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("/dados/agent-vision.db"));

  // Formato dos logs.
  fireEvent.click(group("Compatibilidade dos logs"));
  const formats = within(dialog).getByRole("list", { name: "Formato dos logs" });
  const rows = within(formats).getAllByRole("listitem");
  expect(rows[1]!.textContent).toContain("Sessões locais · 497 desconhecidas de 4.000 linhas");
  expect(rows[1]!.textContent).toContain("model_usage ×497");

  // O que quase não muda é lido na abertura; só a saúde fica no intervalo.
  expect(system).toHaveBeenCalledTimes(1);
  expect(health.mock.calls.length).toBeGreaterThanOrEqual(1);
});

test("a aba Sistema separa daemon fora, acesso negado e /system com erro com o /health de pé", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const system = vi.spyOn(api, "system").mockRejectedValue(new ApiError("falhou", 500, "internal"));
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const { dialog } = await openSystem();
  await waitFor(() => expect(within(dialog).getByText("conectado, com problemas")).toBeTruthy());
  expect(within(dialog).getByText(/O daemon respondeu com erro interno \(500\)/)).toBeTruthy();
  expect(within(dialog).queryByText("daemon indisponível")).toBeNull();

  system.mockRejectedValue(new ApiError("Token inválido", 401, "unauthorized"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).getByText("acesso negado")).toBeTruthy());

  system.mockRejectedValue(new TypeError("Failed to fetch"));
  vi.mocked(api.health).mockRejectedValue(new TypeError("Failed to fetch"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).getByText("daemon indisponível")).toBeTruthy());
  expect(within(dialog).getByText(/O daemon não responde neste endereço/)).toBeTruthy();
});

test("a aba Sistema guarda a última leitura boa e diz que está velha quando o daemon cai", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const system = vi.spyOn(api, "system").mockResolvedValue(systemInfoDefaults);
  const health = vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const { dialog, value } = await openSystem();
  expect(await value("Versão")).toBe("0.1.0");
  system.mockRejectedValue(new TypeError("Failed to fetch"));
  health.mockRejectedValue(new TypeError("Failed to fetch"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).getByText("daemon indisponível")).toBeTruthy());
  expect(within(dialog).getByText(/mostrando a última leitura boa/)).toBeTruthy();
  expect(await value("Versão")).toBe("0.1.0");
});

test("\"Verificar novamente\" confere tudo outra vez, e o que se resolveu sai da lista", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue(systemInfoDefaults);
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  const problems = vi.spyOn(api, "problems").mockResolvedValue(report({ kind: "tool_login", provider: "azure_devops", name: "az" }));
  const { dialog } = await openSystem();
  const attention = await within(dialog).findByRole("list", { name: /^Atenção/ });
  expect(attention.textContent).toContain("az está sem login");
  problems.mockResolvedValue(report());
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).queryByRole("list", { name: /^Atenção/ })).toBeNull());
  expect(problems.mock.calls.filter(([check]) => check)).toHaveLength(2);
});

test("a aba Sistema mostra o sandbox indisponível e os plugins bloqueados, com o grupo aberto", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue({
    ...systemInfoDefaults,
    plugin_sandbox: { available: false, kind: "missing", reason: "o bubblewrap (bwrap) não está instalado" },
    plugins_dir: "/dados/plugins",
  });
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  vi.spyOn(api, "plugins").mockResolvedValue([
    { id: "a", status: "enabled", runtime: "blocked", runtime_reason: "sandbox" },
    { id: "b", status: "enabled", runtime: "running" },
  ] as never);
  vi.spyOn(api, "problems").mockResolvedValue(report({ kind: "sandbox" }, { kind: "plugins_blocked", plugins: ["Loja"] }));
  const { dialog, value, group } = await openSystem();
  const attention = await within(dialog).findByRole("list", { name: /^Atenção/ });
  await waitFor(() => expect(attention.textContent).toContain("Sandbox dos plugins indisponível"));
  expect(attention.textContent).toContain("1 plugin bloqueado: Loja");
  await waitFor(() => expect(group("Plugins e sandbox").getAttribute("aria-expanded")).toBe("true"));
  expect(await value("Sandbox dos plugins (bubblewrap)")).toBe("bubblewrap não encontrado: os plugins ficam bloqueados");
  const sandbox = within(dialog).getByText("Sandbox dos plugins (bubblewrap)", { selector: "dt" }).nextElementSibling!;
  expect(sandbox.textContent).toContain("reinicie o daemon");
  expect(await value("Plugins")).toBe("ativos: 1 · bloqueados: 1 · com falha: 0 · total: 2");
  // "Ver" leva à linha e a destaca.
  fireEvent.click(within(attention).getByRole("button", { name: /Ver detalhe: Sandbox dos plugins/ }));
  await waitFor(() => expect(dialog.querySelector('[data-system-field="pluginSandbox"]')?.hasAttribute("data-highlight")).toBe(true));
});

test("a busca da central acha as linhas do Sistema pela variável e abre o grupo certo", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue({ ...systemInfoDefaults, jdk_dirs: [] });
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  const search = within(dialog).getByRole("searchbox", { name: "Buscar nas configurações" });
  fireEvent.change(search, { target: { value: "AV_JDK_DIRS" } });
  expect(await within(dialog).findByText("AV_JDK_DIRS", { selector: "code > mark, code" })).toBeTruthy();
  fireEvent.change(search, { target: { value: "AV_MAX_RUNNING" } });
  fireEvent.click(await within(dialog).findByRole("button", { name: "Abrir Tarefas ao mesmo tempo por projeto (fila) no Sistema" }));
  await waitFor(() => expect(within(dialog).getByRole("button", { name: /^Orquestração e fila/ }).getAttribute("aria-expanded")).toBe("true"));
  await waitFor(() => expect(dialog.querySelector('[data-system-field="maxRunning"]')?.hasAttribute("data-highlight")).toBe(true));
});

const usageDiagnostics: Diagnostics = {
  version: "1.0.0", system: "linux", generated_at: "2026-12-29T00:00:00Z", days: 7, keep_days: 30,
  plugins: [{
    name: "github", versions: ["1.0.0"], health: "attention", failing: "login", origins: [{ origin: "app", calls: 3 }], failures: [{ outcome: "login", calls: 1 }],
    limits: [{ host: "api.github.com", limit: 5000, remaining: 10 }], crashes: 0,
    methods: [{ name: "pulls/list", calls: 3, errors: 1, avg_ms: 20, max_ms: 90 }], hosts: [{ name: "", calls: 1, errors: 1, avg_ms: 0, max_ms: 0 }],
  }],
  tools: [{
    source: "conexão 1", tool: "ferramenta 1", calls: 4, failures: [{ outcome: "canceled", calls: 1 }], avg_ms: 12, max_ms: 900, waits: false,
    avg_catalog_ms: 2, avg_bytes: 100, max_bytes: 400, cut_calls: 0,
  }],
};

test("o diagnóstico mostra o texto inteiro antes de copiar e esconde a pasta do usuário", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue({ ...systemInfoDefaults, home: "/home/ana", db_path: "/home/ana/.local/share/av.db" });
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  vi.spyOn(api, "diagnostics").mockResolvedValue(usageDiagnostics);
  const { dialog: settings } = await openSystem();
  fireEvent.click(await within(settings).findByRole("button", { name: "Diagnóstico" }));
  const dialog = await screen.findByRole("dialog", { name: "Diagnóstico" });
  const preview = await within(dialog).findByLabelText("Prévia do relatório");
  expect(writeText).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("button", { name: "Copiar diagnóstico" }));
  await waitFor(() => expect(writeText).toHaveBeenCalled());
  const report = writeText.mock.calls[0]![0] as string;
  expect(report).toBe(preview.textContent);
  expect(report).toContain("github: health=attention failing=login");
  expect(report).toContain("conexão 1 · ferramenta 1: calls=4 failures=canceled:1");
  expect(report).toContain("db_path: ~/.local/share/av.db");
  expect(report).not.toContain("/home/ana");
  expect(report).not.toContain("ana\n");
  expect(report).toContain("logged_in=true");
  fireEvent.click(within(dialog).getByRole("switch", { name: "Esconder caminhos pessoais" }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Copiar diagnóstico" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledTimes(2));
  expect(writeText.mock.calls[1]![0]).toContain("db_path: /home/ana/.local/share/av.db");
});

test("o limite de CPU e memória vem desligado, salva as porcentagens e mostra a recusa do sistema", async () => {
  const off = { enabled: false, cpu_percent: 70, memory_percent: 60 };
  vi.spyOn(api, "resourceLimits").mockResolvedValue({ settings: off, supported: true, active: false });
  const save = vi.spyOn(api, "saveResourceLimits").mockRejectedValueOnce(new Error("o systemd recusou"))
    .mockImplementation(async (settings) => ({ settings, supported: true, active: true }));
  const { ResourceLimitsPanel } = await import("@/components/settings/ResourceLimitsPanel");
  render(<QueryClientProvider client={new QueryClient()}><ResourceLimitsPanel /></QueryClientProvider>);

  const enabled = await screen.findByRole("switch", { name: "Limitar o que os agents e serviços usam" });
  expect(enabled.getAttribute("aria-checked")).toBe("false");
  expect(screen.queryByRole("combobox", { name: "CPU" })).toBeNull();
  fireEvent.click(enabled);
  fireEvent.click(screen.getByRole("combobox", { name: "CPU" }));
  fireEvent.click(await screen.findByRole("option", { name: "50%" }));
  fireEvent.click(screen.getByRole("button", { name: "Salvar limite" }));
  expect((await screen.findByRole("alert")).textContent).toContain("o systemd recusou");
  fireEvent.click(screen.getByRole("button", { name: "Salvar limite" }));
  expect(await screen.findByText("Limite salvo.")).toBeTruthy();
  expect(save.mock.calls[1]![0]).toEqual({ enabled: true, cpu_percent: 50, memory_percent: 60 });
});

test("sem systemd, o limite de CPU e memória não pode ser ligado", async () => {
  vi.spyOn(api, "resourceLimits").mockResolvedValue({
    settings: { enabled: false, cpu_percent: 70, memory_percent: 60 }, supported: false, active: false,
  });
  const { ResourceLimitsPanel } = await import("@/components/settings/ResourceLimitsPanel");
  render(<QueryClientProvider client={new QueryClient()}><ResourceLimitsPanel /></QueryClientProvider>);
  expect(await screen.findByText("Só no Linux com systemd.")).toBeTruthy();
  expect(screen.getByRole("switch").hasAttribute("disabled") || screen.getByRole("switch").getAttribute("aria-disabled") === "true").toBe(true);
});

test("os limites de subtarefas são salvos no campo, voltam ao padrão e mostram a gravação que falhou", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const base = systemInfoDefaults.subtask_limits!;
  let limits = base;
  vi.spyOn(api, "system").mockImplementation(async () => ({ ...systemInfoDefaults, subtask_limits: limits }));
  const save = vi.spyOn(api, "saveSubtaskLimits").mockImplementation(async ({ max_active }) => {
    limits = { ...base, max_active: { ...base.max_active, value: max_active ?? 10, saved: max_active ?? null } };
    return limits;
  });
  const { dialog } = await openSystem();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Limites" }));
  const field = await within(dialog).findByRole<HTMLInputElement>("spinbutton", { name: "Subtarefas simultâneas" });
  const row = field.closest<HTMLElement>("[data-system-field]")!;
  const reset = () => within(row).queryByRole("button", { name: "Restaurar o padrão: Subtarefas simultâneas" });
  expect(field.value).toBe("10");
  expect(row.textContent).toContain("De 1 a 100; padrão 10");
  expect(reset()).toBeNull();

  const type = (value: string) => {
    fireEvent.change(field, { target: { value } });
    fireEvent.blur(field);
  };
  type("6");
  await waitFor(() => expect(row.textContent).toContain("salvo no app"));
  expect(save).toHaveBeenLastCalledWith({ max_active: 6 }, expect.anything());
  expect(field.value).toBe("6");
  // Sem mudança ou vazio, nada é pedido; acima da faixa, vale o máximo.
  type("6");
  type("");
  expect(field.value).toBe("6");
  expect(save).toHaveBeenCalledTimes(1);
  type("500");
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ max_active: 100 }, expect.anything()));
  await waitFor(() => expect(reset()?.hasAttribute("disabled")).toBe(false));

  save.mockRejectedValueOnce(new Error("o banco está ocupado"));
  type("7");
  expect((await within(row).findByRole("alert")).textContent).toBe("Não foi salvo: o banco está ocupado");
  expect(field.value).toBe("100");

  fireEvent.click(reset()!);
  await waitFor(() => expect(field.value).toBe("10"));
  expect(save).toHaveBeenLastCalledWith({ max_active: null }, expect.anything());
  expect(within(row).queryByRole("alert")).toBeNull();
  expect(reset()).toBeNull();
});

test("o limite digitado enquanto o anterior ainda grava também é salvo", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const base = systemInfoDefaults.subtask_limits!;
  let limits = base;
  vi.spyOn(api, "system").mockImplementation(async () => ({ ...systemInfoDefaults, subtask_limits: limits }));
  const done: (() => void)[] = [];
  const save = vi.spyOn(api, "saveSubtaskLimits").mockImplementation(({ max_active }) => new Promise((resolve) => {
    done.push(() => {
      limits = { ...base, max_active: { ...base.max_active, value: max_active!, saved: max_active! } };
      resolve(limits);
    });
  }));
  const { dialog } = await openSystem();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Limites" }));
  const field = await within(dialog).findByRole<HTMLInputElement>("spinbutton", { name: "Subtarefas simultâneas" });
  const type = (value: string) => {
    fireEvent.change(field, { target: { value } });
    fireEvent.blur(field);
  };
  type("6");
  await waitFor(() => expect(done).toHaveLength(1));
  type("8");
  await act(async () => done[0]!());
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ max_active: 8 }, expect.anything()));
  await act(async () => done[1]!());
  await waitFor(() => expect(field.value).toBe("8"));
});

test("um daemon que ainda não conhece as esperas salva os outros limites sem acusar erro", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const { max_watches: _, ...old } = systemInfoDefaults.subtask_limits!;
  let limits = old as SubtaskLimits;
  vi.spyOn(api, "system").mockImplementation(async () => ({ ...systemInfoDefaults, subtask_limits: limits }));
  vi.spyOn(api, "saveSubtaskLimits").mockImplementation(async () => {
    limits = { ...limits, max_active: { ...limits.max_active, value: 6, saved: 6 } };
    return limits;
  });
  const { dialog } = await openSystem();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Limites" }));
  const field = await within(dialog).findByRole<HTMLInputElement>("spinbutton", { name: "Subtarefas simultâneas" });
  const row = field.closest<HTMLElement>("[data-system-field]")!;
  fireEvent.change(field, { target: { value: "6" } });
  fireEvent.blur(field);
  await waitFor(() => expect(row.textContent).toContain("salvo no app"));
  expect(within(row).queryByRole("alert")).toBeNull();
});

test("o limite de subtarefas definido por variável aparece travado e diz qual é", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const base = systemInfoDefaults.subtask_limits!;
  vi.spyOn(api, "system").mockResolvedValue({
    ...systemInfoDefaults,
    // AV_MAX_DEPTH está definida com um valor inválido: não trava.
    env_set: ["AV_MAX_SUBTASKS", "AV_MAX_DEPTH"],
    subtask_limits: { ...base, max_active: { ...base.max_active, value: 5, saved: 7, locked: true } },
  });
  const { dialog } = await openSystem();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Limites" }));
  const field = await within(dialog).findByRole<HTMLInputElement>("spinbutton", { name: "Subtarefas simultâneas" });
  const row = field.closest<HTMLElement>("[data-system-field]")!;
  expect([field.disabled, field.value]).toEqual([true, "5"]);
  expect(document.getElementById(field.getAttribute("aria-describedby")!)!.textContent)
    .toBe("Definido por AV_MAX_SUBTASKS no ambiente do daemon. Para mudar aqui, remova a variável e reinicie o daemon. O valor salvo no app (7) volta a valer.");
  expect(row.textContent).toContain("definida no ambiente");
  expect(within(row).queryByRole("button", { name: /^Restaurar o padrão/ })).toBeNull();
  const depth = within(dialog).getByRole<HTMLInputElement>("spinbutton", { name: "Níveis de subtarefas" });
  expect(depth.disabled).toBe(false);
  expect(depth.closest("[data-system-field]")!.textContent).not.toContain("definida no ambiente");
});

test("o limite mudado em outra janela aparece pelo aviso do WebSocket", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const sockets: { onmessage?: (msg: { data: string }) => void }[] = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (msg: { data: string }) => void;
    constructor() {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    close() {}
    send() {}
  });
  const base = systemInfoDefaults.subtask_limits!;
  const system = vi.spyOn(api, "system").mockResolvedValue(systemInfoDefaults);
  const { dialog } = await openSystem();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Limites" }));
  const field = await within(dialog).findByRole<HTMLInputElement>("spinbutton", { name: "Subtarefas simultâneas" });
  system.mockResolvedValue({ ...systemInfoDefaults, subtask_limits: { ...base, max_active: { ...base.max_active, value: 3, saved: 3 } } });
  act(() => sockets.at(-1)?.onmessage?.({ data: JSON.stringify({ kind: "subtask_limits_changed" }) }));
  await waitFor(() => expect(field.value).toBe("3"));
});

test("a CLI de um serviço opcional que falta aparece como opcional, sem alarme", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "agents").mockResolvedValue(systemAgents);
  vi.spyOn(api, "system").mockResolvedValue(systemInfoDefaults);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const { dialog, group } = await openSystem();
  await within(dialog).findByRole("button", { name: /^Ferramentas externas/ });
  const section = group("Ferramentas externas");
  if (section.getAttribute("aria-expanded") === "false") fireEvent.click(section);
  const row = await waitFor(() => dialog.querySelector<HTMLElement>('[data-system-field="tool.ai-memory"]')!);
  expect(within(row).getByText("(opcional)")).toBeTruthy();
  expect(row.querySelector(".text-failed, .bg-failed")).toBeNull();
});

test("o teto da cópia das conversas só aparece em quem recebe máquinas, e 0 é sem limite", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const system = vi.spyOn(api, "system").mockResolvedValue({ ...systemInfoDefaults, machines_addr: "0.0.0.0:7318", remote_cache_mb: 512, remote_code_mb: 200 });
  const label = "Cópia das conversas de outras máquinas";
  const openDaemon = async () => {
    const opened = await openSystem();
    const group = await within(opened.dialog).findByRole("button", { name: /^Daemon/ });
    if (group.getAttribute("aria-expanded") !== "true") fireEvent.click(group);
    return opened;
  };
  const first = await openDaemon();
  expect(await first.value(label)).toBe("512 MB");
  expect(await first.value("Maior pacote de commits trocado com outra máquina")).toBe("200 MB");
  cleanup();
  system.mockResolvedValue({ ...systemInfoDefaults, machines_addr: "0.0.0.0:7318", remote_cache_mb: 0 });
  const second = await openDaemon();
  expect(await second.value(label)).toBe("sem limite");
  cleanup();
  system.mockResolvedValue({ ...systemInfoDefaults, machines_addr: null, remote_cache_mb: 0 });
  const third = await openDaemon();
  expect(await third.value("Porta das outras máquinas")).toBe("desligada; nenhuma outra máquina liga aqui");
  expect(within(third.dialog).queryByText(label)).toBeNull();
});
