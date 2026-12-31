import { expect, test } from "vitest";
import { ApiError, type AgentInfo, type DaemonHealth, type PluginInfo, type SystemTools } from "@/api";
import i18n from "@/lib/i18n";
import type { SystemProblem } from "@/lib/problems";
import { cacheFor, connectionState, diagnosticReport, every, hideHome, pluginCounts } from "@/lib/system-diagnostics";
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

test("os plugins contam por estado: com falha, bloqueados e ativos", () => {
  expect(pluginCounts([plugin("enabled", "running"), plugin("enabled", "crashed"), plugin("disabled", "not_started"), plugin("invalid", "not_started"), plugin("needs_approval", "not_started")]))
    .toEqual({ total: 5, active: 1, blocked: 1, failed: 2 });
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
  const common = { severity: "warning" as const, text: "", remedies: [] };
  const problems: SystemProblem[] = [
    { ...common, id: "a", kind: "cli_configured", agent: "codex", name: "Codex", env: "AV_CODEX_BIN", path: "/home/ana/codex" },
    { ...common, id: "b", kind: "plugins_failed", plugins: ["Jira da Acme"] },
    { ...common, id: "c", kind: "plugin_usage", plugin: "jira-da-acme", name: "Jira da Acme", problem: { kind: "unstable", crashes: 4 } },
  ];
  const report = diagnosticReport({ ...input, problems }, { hidePaths: true });
  expect(report).toContain("- warning cli_configured (name=Codex env=AV_CODEX_BIN path=~/codex)\n- warning plugins_failed (count=1)\n");
  expect(report.toLowerCase()).not.toContain("acme");
  const shown = diagnosticReport(input, { hidePaths: false });
  expect(shown).toContain("db_path: /home/ana/.local");
  expect(hideHome("C:\\Users\\ana\\app\\av.exe", null)).toBe("~\\app\\av.exe");
});
