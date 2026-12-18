import { expect, test } from "vitest";
import { ApiError, type AgentInfo, type DaemonHealth, type PluginInfo, type SystemTools } from "@/api";
import i18n from "@/lib/i18n";
import {
  cacheFor, connectionState, diagnosticReport, every, hideHome, pluginCounts, problemGroups, spending, systemProblems,
} from "@/lib/system-diagnostics";
import { systemInfoDefaults as system } from "@/test/fixtures";

const health: DaemonHealth = { ok: true, version: "0.1.0", tasks: { running: 0, queued: 0, processes: 0 }, spent_last_day: 0 };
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

test("gasto zero, gasto indisponível e sem teto são casos diferentes", () => {
  expect(spending(health, system)).toEqual({ kind: "uncapped", spent: 0 });
  expect(spending({ ...health, spent_last_day: null, spent_last_day_error: "no such table" }, system))
    .toEqual({ kind: "unavailable", reason: "no such table" });
  expect(spending({ ok: true, version: "x" }, { ...system, spent_last_day: undefined })).toEqual({ kind: "unknown" });
  const capped = { ...system, limits: { ...system.limits, max_daily_cost: 20 } };
  expect(spending({ ...health, spent_last_day: 5 }, capped)).toEqual({ kind: "capped", spent: 5, max: 20, remaining: 15, percent: 25 });
  expect(spending({ ...health, spent_last_day: 25 }, capped)).toMatchObject({ remaining: 0, percent: 125 });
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
    { provider: "github", binary: "gh", requested: "gh", source: "path", env_var: "AV_GH_BIN", path: "/usr/bin/gh", version: "2.63.0", account: "ana", extension: null, error: null },
    { provider: "azure_devops", binary: "az", requested: "/opt/az", source: "env", env_var: "AV_AZ_BIN", path: null, version: null, account: null, extension: null, error: null },
  ],
  editor: { command: "code", path: null },
  ai_memory: { requested: "ai-memory", source: "path", env_var: "AV_AI_MEMORY_BIN", path: null },
};
const plugin = (status: PluginInfo["status"], runtime: PluginInfo["runtime"]) => ({ status, runtime }) as PluginInfo;

test("os problemas apontam a linha, o grupo e vêm com os erros primeiro", () => {
  const problems = systemProblems({
    system: { ...system, plugin_sandbox: { available: false, kind: "missing", reason: "sem bwrap" } },
    health: { ...health, spent_last_day: null, bus_lagged: 2 },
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
    "warning maxDailyCost spentUnavailable",
    "warning busLagged busLagged",
  ]);
  // A CLI que falta no PATH não é problema (pode não ser usada), nem o ai-memory, que é opcional.
  expect(problems.some((p) => p.field === "cli.agy" || p.field === "tool.ai_memory")).toBe(false);
  expect(problemGroups(problems)).toEqual(["clis", "plugins", "orchestration", "daemon"]);
  // Plataforma sem sandbox não é defeito.
  expect(systemProblems({ system: { ...system, plugin_sandbox: { available: false, kind: "unsupported", reason: "Windows" } } })).toEqual([]);
  expect(pluginCounts([plugin("enabled", "running"), plugin("disabled", "not_started"), plugin("invalid", "not_started")]))
    .toEqual({ total: 3, active: 1, blocked: 0, failed: 1 });
});

test("o diagnóstico só leva os campos da lista e esconde a pasta do usuário", () => {
  const info = {
    ...system,
    home: "/home/ana",
    db_path: "/home/ana/.local/share/agent-vision/agent-vision.db",
    benchmarks: { ttl_hours: 24, tier: "free" as const, key_configured: true, key_source: "stored" as const, cached_models: 3, fetched_at: null, stale: false },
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
  expect(hidden).toContain("key=stored");
  expect(hidden).toContain("logged_in=true");
  expect(hidden).not.toContain("ana-secreta");
  expect(hidden).toContain("codex: available=false source=env env=AV_CODEX_BIN requested=/opt/codex");
  const shown = diagnosticReport(input, { hidePaths: false });
  expect(shown).toContain("db_path: /home/ana/.local");
  expect(hideHome("C:\\Users\\ana\\app\\av.exe", null)).toBe("~\\app\\av.exe");
});
