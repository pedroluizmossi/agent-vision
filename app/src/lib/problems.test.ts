import { expect, test } from "vitest";
import type { AgentInfo, PluginInfo, Problem } from "@/api";
import i18n from "@/lib/i18n";
import { isSystemProblem, problemField, problemGroups, problemTarget, problemText, settingsAttention, type SystemProblem } from "@/lib/problems";
import { LOGIN_COMMANDS, remediesOf } from "@/lib/remedies";
import { systemField } from "@/lib/system-fields";

const base = { id: "", severity: "warning" as const, text: "", remedies: [] };
const ALL: SystemProblem[] = [
  { ...base, kind: "no_cli", severity: "error" },
  { ...base, kind: "cli_configured", severity: "error", agent: "codex", name: "Codex", env: "AV_CODEX_BIN", path: "/opt/codex" },
  { ...base, kind: "cli_version", agent: "omp", name: "Oh My Pi" },
  { ...base, kind: "cli_login", agent: "agy", name: "Antigravity" },
  { ...base, kind: "tool_configured", severity: "error", provider: "github", name: "gh", env: "AV_GH_BIN", path: "/opt/gh" },
  { ...base, kind: "tool_login", provider: "azure_devops", name: "az" },
  { ...base, kind: "editor_missing", command: "code" },
  { ...base, kind: "sandbox" },
  { ...base, kind: "plugins_failed", plugins: ["Jira"] },
  { ...base, kind: "plugins_blocked", plugins: ["Jira", "Loja"] },
  { ...base, kind: "plugin_usage", plugin: "gh", name: "GitHub", problem: { kind: "failing", outcome: "login", host: null, at: "" } },
  { ...base, kind: "bus_lagged", count: 2 },
  { ...base, kind: "unknown_lines", count: 1 },
  { ...base, kind: "benchmarks_stale" },
];
const failed: Problem = { ...base, kind: "task_failed", task: "t", title: "Loja", agent: "codex", cause: "auth", interrupted: false };

test("todo problema tem texto nos dois idiomas e um lugar que existe", async () => {
  for (const language of ["en", "pt-BR"]) {
    await i18n.changeLanguage(language);
    for (const problem of ALL) {
      const text = problemText(i18n.t, problem);
      expect(text, `${language} ${problem.kind}`).not.toMatch(/settings\.system|{{|undefined/);
      expect(systemField(problemField(problem)), problem.kind).toBeDefined();
    }
  }
  expect(ALL.filter((p) => p.kind === "plugins_blocked" || p.kind === "plugin_usage").map((p) => problemText(i18n.t, p))).toEqual([
    "2 plugins bloqueados: Jira, Loja", "GitHub: O login não existe ou foi recusado. Entre de novo e teste a conexão.",
  ]);
  expect(problemGroups(ALL)).toEqual(["clis", "plugins", "daemon", "formats", "benchmarks"]);
  expect(problemTarget(ALL[1]!)).toEqual({ field: "system:cli.codex" });
  // O serviço de um plugin de fora não tem linha: abre a página dele.
  expect(problemTarget({ ...base, kind: "tool_login", provider: "jira", name: "jira" })).toEqual({ tab: "extensions/providers" });
});

test("o cabeçalho só avisa o que está em uso, e as Configurações apontam onde", () => {
  const agents: AgentInfo[] = [
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: null, available: false, source: "path" },
  ];
  const of = (kinds: string[], more = {}) =>
    settingsAttention({ problems: ALL.filter((p) => kinds.includes(p.kind)), defaultAgent: "claude_code", agents, ...more });
  // Uma CLI que não é a padrão, um login que falta e o editor: só dentro das Configurações.
  expect(of(["cli_version", "cli_login", "editor_missing"])).toEqual({
    header: null, areas: { models: "warning", system: "warning" },
    topics: { "models/omp": "warning", "models/agy": "warning", "system/diagnostics": "warning" },
  });
  expect(of(["tool_login"])).toEqual({ header: { severity: "warning", count: 1 }, areas: { extensions: "warning" }, topics: { "extensions/providers": "warning" } });
  expect(of(["cli_configured", "plugins_failed"]).header).toEqual({ severity: "error", count: 2 });
  // O sandbox só atrapalha quem tem um plugin ligado.
  expect(of(["sandbox"]).header).toBeNull();
  expect(of(["sandbox"], { plugins: [{ status: "enabled" } as PluginInfo] }).header).toEqual({ severity: "warning", count: 1 });
  // A CLI padrão do app que não está na máquina: quem sabe da escolha é o app.
  expect(settingsAttention({ agents, defaultAgent: "codex" })).toEqual({ header: { severity: "error", count: 1 }, areas: { models: "error" }, topics: { "models/codex": "error" } });
  // A tarefa que falhou não é problema das Configurações.
  expect(isSystemProblem(failed)).toBe(false);
  expect(settingsAttention({ problems: [failed] })).toEqual({ header: null, areas: {}, topics: {} });
});

test("os consertos de uma falha vêm do core e respeitam a tarefa", () => {
  const task = { session_id: "s", worktree: null };
  expect(remediesOf({ ...task, failure: "auth" })).toEqual(["login", "retry", "handoff"]);
  expect(remediesOf({ ...task, failure: "rate_limit", session_id: null })).toEqual(["retry"]);
  expect(remediesOf({ ...task, failure: "timeout" })).toEqual(["edit_retry"]);
  expect(remediesOf({ ...task, failure: null })).toEqual(["retry"]);
  expect(LOGIN_COMMANDS.claude_code).toBe("claude auth login");
});
