import { expect, test } from "vitest";
import { ApiError, type AgentInfo, type DaemonHealth, type PluginInfo, type PluginUsage, type SystemTools } from "@/api";
import i18n from "@/lib/i18n";
import {
  cacheFor, connectionState, diagnosticReport, every, hideHome, pluginCounts, problemGroups, settingsAttention, systemProblems,
} from "@/lib/system-diagnostics";
import { systemInfoDefaults as system } from "@/test/fixtures";

const health: DaemonHealth = { ok: true, version: "0.1.0", tasks: { running: 0, queued: 0, processes: 0 } };
const network = new TypeError("Failed to fetch");

test("a conexão separa saudável, sem acesso, indisponível, com problema e dado velho", () => {
  expect(connectionState({}, {}).state).toBe("connecting");
  expect(connectionState({ data: system, updatedAt: 10 }, { data: health, updatedAt: 20 })).toEqual({ state: "healthy", stale: false, updatedAt: 20 });
  // `/health` de pé e `/system` com erro interno: o daemon responde, mas algo está errado.
  const degraded = connectionState({ error: new ApiError("falhou", 500, "internal") }, { data: health, updatedAt: 1 });
  expect(degraded).toMatchObject({ state: "degraded", reason: "server", status: 500, stale: true });
  expect(connectionState({ error: new ApiError("rota", 404) }, { data: health }).reason).toBe("not_found");
  expect(connectionState({ error: new ApiError("token", 401, "unauthorized") }, { data: { ok: true, version: "0.1.0" } }).state).toBe("denied");
  expect(connectionState({ error: network }, { error: network })).toMatchObject({ state: "offline", reason: "network", stale: false });
  // Falha depois de uma leitura boa: o dado antigo fica e a tela diz que está velho.
  expect(connectionState({ data: system, error: network, updatedAt: 5 }, { data: health, error: network, updatedAt: 6 }))
    .toMatchObject({ state: "offline", stale: true, updatedAt: 6 });
  expect(connectionState({ data: system }, { data: { ...health, version: "0.2.0" } }).reason).toBe("version_changed");
});

test("durações: prazo, frequência e zero como consultar a cada uso", async () => {
  await i18n.changeLanguage("pt-BR");
  const t = i18n.t.bind(i18n);
  expect(every(t, 5).replace(/\s/g, " ")).toBe("a cada 5 s");
  expect(every(t, 0)).toBe("desligada");
  expect(cacheFor(t, 300).replace(/\s/g, " ")).toBe("5 min");
  expect(cacheFor(t, 0)).toBe("Consultar a cada uso");
});

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", requested: "claude", source: "path", env_var: "AV_CLAUDE_BIN", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", requested: "/opt/codex", source: "env", env_var: "AV_CODEX_BIN", path: null, available: false },
  { kind: "agy", label: "Antigravity", binary: "agy", requested: "agy", source: "path", env_var: "AV_AGY_BIN", path: null, available: false },
];
const tools: SystemTools = {
  integrations: [
    { provider: "github", name: "GitHub", login: "gh auth login", binary: "gh", requested: "gh", source: "path", env_var: "AV_GH_BIN", path: "/usr/bin/gh", version: "2.63.0", account: "ana", error: null, optional: false },
    { provider: "azure_devops", name: "Azure DevOps", login: "az login", binary: "az", requested: "/opt/az", source: "env", env_var: "AV_AZ_BIN", path: null, version: null, account: null, error: null, optional: false },
    { provider: "ai-memory", name: "ai-memory", login: "ai-memory setup", binary: "ai-memory", requested: "ai-memory", source: "path", env_var: "AV_AI_MEMORY_BIN", path: null, version: null, account: null, error: "não instalado", optional: true },
  ],
  editor: { command: "code", path: null },
};
const plugin = (status: PluginInfo["status"], runtime: PluginInfo["runtime"]) => ({ status, runtime }) as PluginInfo;

test("os problemas apontam a linha, o grupo e vêm com os erros primeiro", () => {
  const problems = systemProblems({
    system: { ...system, plugin_sandbox: { available: false, kind: "missing", reason: "sem bwrap" } },
    health: { ...health, bus_lagged: 2 },
    agents, tools, versionErrors: ["claude_code"],
    plugins: [plugin("enabled", "running"), plugin("enabled", "crashed"), plugin("needs_approval", "not_started")],
  });
  expect(problems.map((p) => `${p.severity} ${p.field} ${p.key.replace("settings.system.problem.", "")}`)).toEqual([
    "error cli.codex cliConfigured",
    "error tool.azure_devops toolConfigured",
    "warning cli.claude_code cliVersion",
    "warning tool.editor editorMissing",
    "warning pluginSandbox sandbox",
    "warning pluginCounts pluginsFailed",
    "warning pluginCounts pluginsBlocked",
    "warning busLagged busLagged",
  ]);
  // A CLI que falta no PATH não é problema (pode não ser usada), nem o ai-memory, que é opcional.
  expect(problems.some((p) => p.field === "cli.agy" || p.field === "tool.ai-memory")).toBe(false);
  expect(problemGroups(problems)).toEqual(["clis", "plugins", "daemon"]);
  // Plataforma sem sandbox não é defeito.
  expect(systemProblems({ system: { ...system, plugin_sandbox: { available: false, kind: "unsupported", reason: "Windows" } } })).toEqual([]);
  expect(pluginCounts([plugin("enabled", "running"), plugin("disabled", "not_started"), plugin("invalid", "not_started")]))
    .toEqual({ total: 3, active: 1, blocked: 0, failed: 1 });
});

const attention = (id: string): PluginUsage => ({
  plugin: id, health: "attention", problem: { kind: "failing", outcome: "login", host: null, at: "2026-12-29T00:00:00Z" },
  limits: [], requests: 1, http_requests: 1, origins: [], failures: [], crashes: 0, paused_until: null,
});

test("um plugin em atenção vira um problema com a causa, e o parado não aparece duas vezes", async () => {
  await i18n.changeLanguage("pt-BR");
  const report = { keep_days: 30, plugins: [
    attention("github"), { ...attention("caiu"), health: "stopped" as const },
    { ...attention("instavel"), problem: { kind: "unstable" as const, crashes: 4 } },
  ] };
  const problems = systemProblems({ pluginUsage: report });
  expect(problems.map((p) => i18n.t(p.key, p.values ?? {}))).toEqual([
    "github: O login não existe ou foi recusado. Entre de novo e teste a conexão.",
    "instavel: O plugin caiu 4 vezes nas últimas 24 horas.",
  ]);
  expect(problemGroups(problems)).toEqual(["plugins"]);
  expect(systemProblems({ pluginUsage: { ...report, keep_days: 0 } })).toEqual([]);
  // O mesmo problema não aparece duas vezes: a CLI sem login já diz tudo.
  const github = { ...tools.integrations[0]!, provider: "github", path: "/usr/bin/gh", source: "path" as const, error: "sem login" };
  const both = systemProblems({ tools: { ...tools, integrations: [github] }, pluginUsage: { keep_days: 30, plugins: [attention("github")] } });
  expect(both.filter((p) => p.field === "tool.github" || p.id === "plugin:github").map((p) => p.id)).toEqual(["tool.github:toolLogin"]);
});

test("o diagnóstico só leva os campos da lista e esconde a pasta do usuário", () => {
  const info = {
    ...system,
    home: "/home/ana",
    db_path: "/home/ana/.local/share/agent-vision/agent-vision.db",
    benchmarks: { ttl_hours: 24, provider: "artificial-analysis", key_configured: true, cached_models: 3, fetched_at: null, stale: false },
    claude_homes: ["/home/ana/.claude"],
  };
  const withAccount: SystemTools = { ...tools, integrations: [{ ...tools.integrations[0]!, account: "ana-secreta" }] };
  const input = {
    system: info, health, agents, tools: withAccount, connection: connectionState({ data: info }, { data: health }),
    problems: [], now: new Date("2026-12-18T10:00:00Z"),
  };
  const hidden = diagnosticReport(input, { hidePaths: true });
  expect(hidden).toContain("db_path: ~/.local/share/agent-vision/agent-vision.db");
  expect(hidden).not.toContain("/home/ana");
  expect(hidden).toContain("key=true");
  expect(hidden).toContain("logged_in=true");
  expect(hidden).not.toContain("ana-secreta");
  expect(hidden).toContain("codex: available=false source=env env=AV_CODEX_BIN requested=/opt/codex");
  // Com a medição desligada, a parte dos plugins não aparece vazia.
  const usage = { version: "1", system: "linux", generated_at: "", days: 7, keep_days: 0, plugins: [], tools: [] };
  const off = diagnosticReport({ ...input, usage }, { hidePaths: true });
  expect(off).not.toContain("## plugin usage");
  expect(off).toContain("## tools (7 days)\n—");
  // O nome de um plugin de fora aparece na tela, e não no texto que sai.
  const named = systemProblems({ plugins: [], pluginUsage: { keep_days: 30, plugins: [attention("jira-da-acme")] } });
  expect(diagnosticReport({ ...input, problems: named }, { hidePaths: true })).not.toContain("acme");
  const shown = diagnosticReport(input, { hidePaths: false });
  expect(shown).toContain("db_path: /home/ana/.local");
  expect(hideHome("C:\\Users\\ana\\app\\av.exe", null)).toBe("~\\app\\av.exe");
});

test("ferramenta de provedor desligado não gera alerta de login, e o cabeçalho só avisa o que está em uso", () => {
  const azNoLogin: SystemTools = {
    integrations: [
      { provider: "azure_devops", name: "Azure DevOps", login: "az login", binary: "az", requested: "az", source: "path", env_var: "AV_AZ_BIN", path: "/usr/bin/az", version: "2.90.0", account: null, error: "sem login", optional: false },
    ],
    editor: { command: "code", path: "/usr/bin/code" },
  };
  const azDisabled = { id: "azure-devops", status: "disabled", runtime: "not_started", manifest: { provides: { provider: "azure_devops" } } } as unknown as PluginInfo;
  const azEnabled = { ...azDisabled, status: "enabled", runtime: "running" } as unknown as PluginInfo;
  const okAgents: AgentInfo[] = [
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "agy", label: "Antigravity", binary: "agy", path: "/bin/agy", available: true },
  ];

  // Com o plugin desligado, az sem login não gera problema nem aviso no cabeçalho.
  expect(systemProblems({ tools: azNoLogin, plugins: [azDisabled] })).toEqual([]);
  const quiet = settingsAttention({ defaultAgent: "claude_code", agents: okAgents, versionErrors: ["agy"], tools: azNoLogin, plugins: [azDisabled] });
  expect(quiet.header).toBeNull();
  expect(quiet.areas).toEqual({ models: "warning" });
  expect(quiet.topics).toEqual({ "models/agy": "warning" });

  // Com o plugin ligado, az sem login avisa no cabeçalho e em Extensões → Provedores.
  expect(systemProblems({ tools: azNoLogin, plugins: [azEnabled] }).map((p) => p.id)).toEqual(["tool.azure_devops:toolLogin"]);
  const active = settingsAttention({ defaultAgent: "claude_code", agents: okAgents, tools: azNoLogin, plugins: [azEnabled] });
  expect(active.header).toEqual({ severity: "warning", count: 1 });
  expect(active.areas).toEqual({ extensions: "warning" });
  expect(active.topics).toEqual({ "extensions/providers": "warning" });
});
