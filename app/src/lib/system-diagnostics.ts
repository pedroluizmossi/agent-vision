// Regras puras da aba Sistema: o estado da conexão com o daemon, os problemas da lista "Atenção", o gasto
// das últimas 24 h, a contagem dos plugins, os textos de duração e o relatório do "Copiar diagnóstico".
// A tela só mostra o que sai daqui.
import type { TFunction } from "i18next";
import {
  ApiError,
  type AgentInfo,
  type AgentKind,
  type CliLink,
  type DaemonHealth,
  type Diagnostics,
  type LogEntry,
  type LogName,
  type PluginInfo,
  type PluginUsageReport,
  type SystemInfo,
  type SystemTools,
  type ToolBinary,
  type ToolCheck,
} from "@/api";
import { span } from "@/lib/format";
import type { SettingsSection } from "@/lib/settings-registry";
import { systemField, type SystemGroup } from "@/lib/system-fields";

// ------------------------------------------------------------------------------------------- conexão

export type ConnectionState = "connecting" | "healthy" | "degraded" | "denied" | "offline";
/** Por que a conexão não está saudável; cada um tem texto próprio, sem depender do texto do daemon. */
export type ConnectionReason = "network" | "unauthorized" | "not_found" | "server" | "response" | "version_changed" | "health_partial";

export interface Connection {
  state: ConnectionState;
  reason?: ConnectionReason;
  status?: number;
  /** O texto do erro, só como detalhe (o daemon escreve em português). */
  detail?: string;
  /** A última leitura falhou, mas a tela ainda mostra a anterior. */
  stale: boolean;
  /** Hora (ms) da leitura boa mais recente. */
  updatedAt?: number;
}

/** O que a aba sabe de uma consulta: o último dado bom, o erro da última tentativa e quando o dado chegou. */
export type Read<T> = { data?: T; error?: unknown; updatedAt?: number };

/** Classifica um erro da API pelo status, nunca pelo texto. Sem status (o `fetch` falhou), o daemon não respondeu. */
export function errorReason(error: unknown): { reason: ConnectionReason; status?: number; detail?: string } {
  const detail = error instanceof Error ? error.message : undefined;
  if (!(error instanceof ApiError)) return { reason: "network", detail };
  const { status } = error;
  if (status === 401 || status === 403) return { reason: "unauthorized", status, detail };
  if (status === 404) return { reason: "not_found", status, detail };
  if (status >= 500) return { reason: "server", status, detail };
  return { reason: "response", status, detail };
}

export function connectionState(system: Read<SystemInfo>, health: Read<DaemonHealth>): Connection {
  const times = [system.data && system.updatedAt, health.data && health.updatedAt].filter((t): t is number => !!t);
  const updatedAt = times.length ? Math.max(...times) : undefined;
  const stale = !!(system.data || health.data) && !!(system.error || health.error);
  const base = { stale, updatedAt };
  const healthErr = health.error ? errorReason(health.error) : undefined;
  const systemErr = system.error ? errorReason(system.error) : undefined;
  if (healthErr?.reason === "unauthorized" || systemErr?.reason === "unauthorized") {
    return { ...base, state: "denied", ...(systemErr?.reason === "unauthorized" ? systemErr : healthErr) };
  }
  // `/health` não pede token: se ele não responde, o daemon está fora.
  if (healthErr?.reason === "network") return { ...base, state: "offline", ...healthErr };
  if (healthErr) return { ...base, state: "degraded", ...healthErr };
  if (systemErr) {
    // O `/health` respondeu: a falha é do `/system` (erro interno, versão sem a rota), não da conexão.
    if (systemErr.reason === "network" && !health.data) return { ...base, state: "offline", ...systemErr };
    return { ...base, state: "degraded", ...systemErr };
  }
  if (!system.data) return { ...base, state: "connecting" };
  if (health.data && health.data.version !== system.data.version) return { ...base, state: "degraded", reason: "version_changed" };
  if (health.data && health.data.tasks == null) return { ...base, state: "degraded", reason: "health_partial" };
  return { ...base, state: "healthy" };
}

// ------------------------------------------------------------------------------------------- plugins

export interface PluginCounts {
  total: number;
  active: number;
  blocked: number;
  failed: number;
}

/** Ativos (ligados e sem falha), bloqueados (sandbox, aprovação pendente) e com falha (caiu, manifesto inválido). */
export function pluginCounts(plugins: readonly PluginInfo[]): PluginCounts {
  const counts = { total: plugins.length, active: 0, blocked: 0, failed: 0 };
  for (const plugin of plugins) {
    if (plugin.status === "invalid" || plugin.runtime === "crashed") counts.failed++;
    else if (plugin.status === "needs_approval" || plugin.runtime === "blocked") counts.blocked++;
    else if (plugin.status === "enabled") counts.active++;
  }
  return counts;
}

// ----------------------------------------------------------------------------------------- durações

/** Prazo ou validade: "5 min". */
export const duration = (secs: number) => span(secs);
/** Frequência: "a cada 5 s"; zero desliga. */
export const every = (t: TFunction, secs: number) => (secs > 0 ? t("settings.system.every", { span: span(secs) }) : t("settings.system.off"));
/** Validade de um cache: zero é consultar a cada uso. */
export const cacheFor = (t: TFunction, secs: number) => (secs > 0 ? span(secs) : t("settings.system.everyUse"));

// ---------------------------------------------------------------------------------------- problemas

export type Severity = "error" | "warning";

export interface Problem {
  /** Único na lista. */
  id: string;
  /** A linha (`SYSTEM_FIELDS`) onde está o detalhe. */
  field: string;
  group: SystemGroup;
  severity: Severity;
  /** Chave do i18n e os valores dela. */
  key: string;
  values?: Record<string, string | number>;
  /** Traz um nome que o usuário escolheu: fica fora do relatório, que já tem a parte do uso com apelidos. */
  named?: boolean;
}

export interface ProblemInput {
  system?: SystemInfo;
  health?: DaemonHealth;
  agents?: readonly AgentInfo[];
  /** As CLIs cujo `--version` falhou. */
  versionErrors?: readonly AgentKind[];
  tools?: SystemTools;
  plugins?: readonly PluginInfo[];
  pluginUsage?: PluginUsageReport;
}

/** Executável pedido numa variável que não existe: o caminho configurado está errado. */
const brokenEnv = (binary: Pick<ToolBinary, "source" | "path"> | Pick<ToolCheck, "source" | "path">) =>
  binary.source === "env" && !binary.path;

export function systemProblems({ system, health, agents, versionErrors, tools, plugins, pluginUsage }: ProblemInput): Problem[] {
  const out: Problem[] = [];
  const add = (field: string, severity: Severity, key: string, values?: Problem["values"], id = `${field}:${key}`) => {
    const def = systemField(field);
    if (def) out.push({ id, field, group: def.group, severity, key: `settings.system.problem.${key}`, values });
  };

  if (agents?.length) {
    for (const agent of agents) {
      if (!agent.available && agent.source === "env") {
        add(`cli.${agent.kind}`, "error", "cliConfigured", { name: agent.label, env: agent.env_var ?? "", path: agent.requested ?? "" });
      }
    }
    if (agents.every((agent) => !agent.available)) add(`cli.${agents[0]!.kind}`, "error", "noCli");
  }
  for (const kind of versionErrors ?? []) {
    const agent = agents?.find((a) => a.kind === kind);
    if (agent?.available) add(`cli.${kind}`, "warning", "cliVersion", { name: agent.label });
  }

  for (const tool of tools?.integrations ?? []) {
    const field = `tool.${tool.provider}`;
    const providerPlugin = plugins?.find((p) => (p.manifest?.provides?.provider ?? p.id) === tool.provider);
    if (brokenEnv(tool)) add(field, "error", "toolConfigured", { name: tool.binary, env: tool.env_var ?? "", path: tool.requested ?? "" });
    else if (tool.path && tool.error && providerPlugin?.status !== "disabled") add(field, "warning", "toolLogin", { name: tool.binary });
  }
  if (tools && !tools.editor.path) add("tool.editor", "warning", "editorMissing", { command: tools.editor.command });

  const sandbox = system?.plugin_sandbox;
  if (sandbox && !sandbox.available && sandbox.kind !== "unsupported") add("pluginSandbox", "warning", "sandbox");
  if (plugins?.length) {
    const counts = pluginCounts(plugins);
    if (counts.failed) add("pluginCounts", "warning", "pluginsFailed", { count: counts.failed });
    if (counts.blocked) add("pluginCounts", "warning", "pluginsBlocked", { count: counts.blocked });
  }

  // O bloqueado e o que caiu já estão na contagem acima.
  for (const usage of pluginUsage && pluginUsage.keep_days > 0 ? pluginUsage.plugins : []) {
    const { problem } = usage;
    if (usage.health !== "attention" || !problem) continue;
    const manifest = plugins?.find((p) => p.id === usage.plugin)?.manifest;
    // A falta de login da CLI do serviço já tem a linha dela.
    const provider = manifest?.provides?.provider ?? usage.plugin;
    if (problem.kind === "failing" && problem.outcome === "login" && out.some((p) => p.field === `tool.${provider}`)) continue;
    const name = manifest?.name ?? usage.plugin;
    const reason = problem.kind === "failing" ? problem.outcome : problem.kind === "limit_low" ? "limitLow" : "unstable";
    const values: Record<string, string | number> = { name, reason };
    if (problem.kind === "unstable") values.crashes = problem.crashes;
    out.push({ id: `plugin:${usage.plugin}`, field: "pluginCounts", group: "plugins", severity: "warning", named: true,
      key: "settings.system.problem.pluginUsage", values });
  }

  if (health?.bus_lagged) add("busLagged", "warning", "busLagged", { count: health.bus_lagged });
  if (health?.unknown_lines) add("formats", "warning", "unknownLines", { count: health.unknown_lines });
  if (system?.benchmarks?.key_configured && system.benchmarks.stale) add("benchmarks", "warning", "benchmarksStale");

  return out.sort((a, b) => (a.severity === b.severity ? 0 : a.severity === "error" ? -1 : 1));
}

/** Os grupos que têm algum problema: abrem sozinhos. */
export const problemGroups = (problems: readonly Problem[]) => [...new Set(problems.map((p) => p.group))];

export interface SettingsAttentionInput extends ProblemInput {
  defaultAgent?: AgentKind;
  cliLinks?: readonly CliLink[];
}

export interface SettingsAttention {
  /** Aviso discreto no botão de Configurações do cabeçalho: só o que afeta o que o usuário usa. */
  header: { severity: Severity; count: number } | null;
  /** Severidade mais forte por área na barra lateral das Configurações. */
  areas: Partial<Record<SettingsSection, Severity>>;
  /** Severidade mais forte por subitem (`models/<agent>`, `extensions/plugins`, `extensions/providers`, `system/diagnostics`). */
  topics: Partial<Record<string, Severity>>;
}

function bump<K extends string>(map: Partial<Record<K, Severity>>, key: K, severity: Severity) {
  if (!map[key] || severity === "error") map[key] = severity;
}

function cliLinkNeedsAttention(cli: CliLink): boolean {
  if (!cli.linked) return cli.available;
  return !cli.command_found || cli.skill === "outdated" || cli.skill === "missing";
}

/**
 * Resume onde há problemas nas Configurações sem gerar ruído:
 * - No cabeçalho do app (`header`), só o que bloqueia o que está ativo (CLI padrão, plugins ligados, provedor ligado sem login, sandbox com plugin ligado).
 * - Na barra lateral (`areas` e `topics`), aponta qual área e tópico têm algo para conferir.
 */
export function settingsAttention(input: SettingsAttentionInput): SettingsAttention {
  const { defaultAgent, agents, versionErrors, cliLinks, plugins, pluginUsage, tools, system } = input;
  const problems = systemProblems(input);
  const areas: Partial<Record<SettingsSection, Severity>> = {};
  const topics: Partial<Record<string, Severity>> = {};
  let headerCount = 0;
  let headerSeverity: Severity | null = null;
  const raiseHeader = (severity: Severity) => {
    headerCount++;
    if (!headerSeverity || severity === "error") headerSeverity = severity;
  };

  // CLIs: cada CLI avisa na própria página e na área CLIs; no cabeçalho só se nenhuma disponível, env quebrada ou CLI padrão com falha.
  if (agents?.length) {
    const noneAvailable = agents.every((a) => !a.available);
    if (noneAvailable) {
      bump(areas, "models", "error");
      raiseHeader("error");
    }
    for (const agent of agents) {
      const broken = !agent.available && agent.source === "env";
      const defaultMissing = !noneAvailable && agent.kind === defaultAgent && !agent.available;
      if (broken || defaultMissing) {
        bump(areas, "models", "error");
        bump(topics, `models/${agent.kind}`, "error");
        raiseHeader("error");
      }
    }
  }
  for (const kind of versionErrors ?? []) {
    const agent = agents?.find((a) => a.kind === kind);
    if (!agent?.available) continue;
    bump(areas, "models", "warning");
    bump(topics, `models/${kind}`, "warning");
    if (kind === defaultAgent) raiseHeader("warning");
  }
  for (const cli of cliLinks ?? []) {
    if (!cliLinkNeedsAttention(cli)) continue;
    bump(areas, "models", "warning");
    bump(topics, `models/${cli.agent}`, "warning");
  }

  // Extensões → Plugins: plugin com falha, bloqueado ou em atenção.
  const counts = plugins?.length ? pluginCounts(plugins) : undefined;
  const activePlugins = plugins?.some((p) => p.status === "enabled") ?? false;
  if (counts && (counts.failed > 0 || counts.blocked > 0)) {
    bump(areas, "extensions", "warning");
    bump(topics, "extensions/plugins", "warning");
    if (counts.failed > 0) raiseHeader("warning");
    if (counts.blocked > 0) raiseHeader("warning");
  }
  for (const usage of pluginUsage && pluginUsage.keep_days > 0 ? pluginUsage.plugins : []) {
    if (usage.health !== "attention" || !usage.problem) continue;
    const plugin = plugins?.find((p) => p.id === usage.plugin);
    if (plugin?.status === "disabled") continue;
    bump(areas, "extensions", "warning");
    bump(topics, "extensions/plugins", "warning");
    raiseHeader("warning");
  }

  // Extensões → Provedores: AV_*_BIN inválido ou provedor ligado sem login.
  for (const tool of tools?.integrations ?? []) {
    const providerPlugin = plugins?.find((p) => (p.manifest?.provides?.provider ?? p.id) === tool.provider);
    if (brokenEnv(tool)) {
      bump(areas, "extensions", "error");
      bump(topics, "extensions/providers", "error");
      raiseHeader("error");
    } else if (tool.path && tool.error && providerPlugin?.status !== "disabled") {
      bump(areas, "extensions", "warning");
      bump(topics, "extensions/providers", "warning");
      if (providerPlugin?.status === "enabled") raiseHeader("warning");
    }
  }

  // Sistema → Estado e diagnóstico: o resto dos problemas (sandbox, barramento, editor, logs desconhecidos, benchmarks).
  const sandbox = system?.plugin_sandbox;
  if (sandbox && !sandbox.available && sandbox.kind !== "unsupported" && activePlugins) {
    raiseHeader("warning");
  }
  for (const problem of problems) {
    const isCli = problem.field.startsWith("cli.");
    const isPluginOrProvider = problem.field === "pluginCounts" || (problem.field.startsWith("tool.") && problem.field !== "tool.editor");
    if (isCli || isPluginOrProvider) continue;
    bump(areas, "system", problem.severity);
    bump(topics, "system/diagnostics", problem.severity);
  }

  return {
    header: headerCount > 0 && headerSeverity ? { severity: headerSeverity, count: headerCount } : null,
    areas,
    topics,
  };
}

// ---------------------------------------------------------------------------------------- relatório

export interface ReportInput extends ProblemInput {
  connection: Connection;
  problems: readonly Problem[];
  /** Plugins e ferramentas, já com apelidos no lugar dos nomes do usuário (`GET /diagnostics`). */
  usage?: Diagnostics;
  /** Versão que cada CLI informou. */
  versions?: Partial<Record<AgentKind, string>>;
  /** Os últimos erros e avisos dos logs do agent-vision (`GET /logs`). */
  logs?: readonly { file: LogName; entries: readonly LogEntry[] }[];
  now: Date;
}

/** Teto de um registro no relatório: o rastro de um erro cabe, um despejo não. */
const MAX_LOG_TEXT = 1_500;

/** Um registro do log em texto, para colar. */
export function formatLogEntry({ at, level, target, text, count }: LogEntry): string {
  return `${at ? `${at} ` : ""}${level.toUpperCase()}${count > 1 ? ` (${count}x)` : ""} ${target}: ${text}`;
}

/** Troca a pasta do usuário por `~` (e, sem ela, os padrões comuns de pasta de usuário). */
export function hideHome(text: string, home: string | null | undefined): string {
  let out = text;
  const root = home?.replace(/[\\/]+$/, "");
  if (root) out = out.split(root).join("~");
  return out
    .replace(/\/home\/[^/\s:;]+/g, "~")
    .replace(/\/Users\/[^/\s:;]+/g, "~")
    .replace(/[A-Za-z]:\\Users\\[^\\\s;]+/gi, "~");
}

/**
 * Relatório em texto para colar numa issue. Só sai o que está nesta função, campo a campo: nunca token,
 * credencial, conta logada, valor de variável de ambiente ou o objeto inteiro de uma resposta. Os logs já vêm
 * sem os segredos conhecidos, mas podem citar pastas e o erro de uma CLI: por isso a pessoa lê antes de mandar. Com
 * `hidePaths`, a pasta do usuário vira `~`.
 */
export function diagnosticReport(input: ReportInput, { hidePaths }: { hidePaths: boolean }): string {
  const { system, health, agents, versions, versionErrors, tools, plugins, connection, problems, usage, logs, now } = input;
  const p = (value: string | null | undefined) => (value == null ? "—" : hidePaths ? hideHome(value, system?.home) : value);
  const v = (value: string | number | boolean | null | undefined) => (value == null || value === "" ? "—" : String(value));
  const lines: string[] = ["# agent-vision diagnostics", `generated_at: ${now.toISOString()}`];
  const section = (title: string) => lines.push("", `## ${title}`);
  const row = (key: string, value: string) => lines.push(`${key}: ${value}`);

  section("connection");
  row("state", connection.state);
  if (connection.reason) row("reason", connection.reason);
  if (connection.status) row("status", String(connection.status));
  row("stale", v(connection.stale));
  if (connection.updatedAt) row("updated_at", new Date(connection.updatedAt).toISOString());

  if (system) {
    section("daemon");
    row("version", system.version);
    row("addr", system.addr);
    row("executable", p(system.executable));
    row("started_at", system.started_at);
    if (health?.uptime_secs != null) row("uptime_secs", String(health.uptime_secs));
    row("db_path", p(system.db_path));
    if (health?.db_bytes != null) row("db_bytes", String(health.db_bytes));
    row("worktrees", p(system.worktrees));
    row("skills_dir", p(system.skills_dir));
    row("plugins_dir", p(system.plugins_dir));
    row("mcp_url", v(system.mcp_url));
    row("shell", `${p(system.shell)} (${v(system.shell_kind)})`);
    row("editor", `${p(system.editor)} (${v(system.editor_source)})`);
    row("env_set", system.env_set?.length ? system.env_set.join(" ") : "—");

    section("limits");
    const l = system.limits;
    for (const [key, value] of [
      ["max_depth", l.max_depth], ["max_active", l.max_active], ["max_tree_tasks", l.max_tree_tasks],
      ["tree_tasks_window_hours", l.tree_tasks_window_hours], ["max_watches", l.max_watches], ["max_finding_wakes", l.max_finding_wakes], ["work_retries", l.work_retries],
      ["work_corrections", l.work_corrections], ["work_timeout_secs", l.work_timeout_secs], ["work_fallback_preset", l.work_fallback_preset], ["max_running", l.max_running],
      ["retry_delay_secs", l.retry_delay_secs], ["prune_days", l.prune_days], ["resume_interrupted", l.resume_interrupted],
      ["repo_status_secs", l.repo_status_secs], ["live_sessions", l.live_sessions], ["live_idle_secs", l.live_idle_secs],
      ["live_background_secs", l.live_background_secs], ["permission_timeout_secs", l.permission_timeout_secs],
      ["bot_runs_per_hour", l.bot_runs_per_hour], ["assistant_actions_per_hour", l.assistant_actions_per_hour],
    ] as const) row(key, v(value));
    for (const [key, value] of [
      ["db_backup", system.db_backup],
      ["session_scan_secs", system.session_scan_secs], ["session_watch_secs", system.session_watch_secs],
      ["work_watch_secs", system.work_watch_secs], ["bot_pr_watch_secs", system.bot_pr_watch_secs],
      ["task_pr_watch_secs", system.task_pr_watch_secs], ["schedules_enabled", system.schedules_enabled],
      ["service_stop_secs", system.service_stop_secs], ["service_health_secs", system.service_health_secs],
      ["task_services_max", system.task_services_max], ["credential_ttl_secs", system.credential_ttl_secs],
      ["stdio_idle_secs", system.stdio_idle_secs], ["tool_output_chars", system.tool_output_chars],
      ["claude_plan_tools", system.claude_plan_tools], ["agent_plan", system.agent_plan], ["codex_reasoning_summary", system.codex_reasoning_summary], ["claude_thinking_summary", system.claude_thinking_summary], ["agent_questions", system.agent_questions], ["sibling_notes", system.sibling_notes], ["conversation_links", system.conversation_links], ["panel_fixes", system.panel_fixes],
    ] as const) row(key, v(value));

    section("plugins");
    const sandbox = system.plugin_sandbox;
    if (sandbox?.available) row("sandbox", `${p(sandbox.tool)} (${sandbox.version})`);
    else if (sandbox) row("sandbox", `unavailable (${v(sandbox.kind)}): ${p(sandbox.reason)}`);
    row("bwrap_bin", p(system.bwrap_bin));
    if (plugins) {
      const counts = pluginCounts(plugins);
      row("plugins", `${counts.total} total · ${counts.active} active · ${counts.blocked} blocked · ${counts.failed} failed`);
    }

    section("benchmarks");
    if (system.benchmarks) {
      const b = system.benchmarks;
      row("benchmarks", `source=${v(b.provider)} key=${b.key_configured} cached=${b.cached_models} stale=${b.stale} fetched_at=${v(b.fetched_at)} ttl_hours=${b.ttl_hours}`);
    }
  }

  if (health) {
    section("health");
    if (health.tasks) row("tasks", `running=${health.tasks.running} queued=${health.tasks.queued} processes=${health.tasks.processes}`);
    row("subscribers", v(health.subscribers));
    row("bus_lagged", v(health.bus_lagged));
    row("terminals", v(health.terminals));
    row("services", v(health.services));
    row("unknown_lines", v(health.unknown_lines));
  }

  if (agents?.length) {
    section("agents");
    for (const agent of agents) {
      const version = versions?.[agent.kind] ?? (versionErrors?.includes(agent.kind) ? "error" : "—");
      row(agent.kind, `available=${agent.available} source=${v(agent.source)} env=${v(agent.env_var)} requested=${p(agent.requested)} path=${p(agent.path)} version=${version}`);
    }
  }

  if (tools) {
    section("tools");
    for (const tool of tools.integrations) {
      row(tool.binary, `source=${v(tool.source)} requested=${p(tool.requested)} path=${p(tool.path)} version=${v(tool.version)} logged_in=${!!tool.path && !tool.error}`);
    }
    row("editor", `source=${v(tools.editor.source)} requested=${p(tools.editor.requested ?? tools.editor.command)} path=${p(tools.editor.path)}`);
  }

  if (usage) {
    const list = <T,>(items: readonly T[], text: (item: T) => string) => (items.length ? items.map(text).join(",") : "none");
    if (usage.keep_days > 0) section("plugin usage");
    for (const plugin of usage.keep_days > 0 ? usage.plugins : []) {
      row(plugin.name, `health=${plugin.health} failing=${v(plugin.failing)} crashes=${plugin.crashes} versions=${list(plugin.versions, String)} failures=${list(plugin.failures, (f) => `${f.outcome}:${f.calls}`)} origins=${list(plugin.origins, (o) => `${o.origin}:${o.calls}`)} limits=${list(plugin.limits, (l) => `${l.host}:${l.remaining}/${l.limit}`)}`);
      for (const [kind, rows] of [["method", plugin.methods], ["host", plugin.hosts]] as const) {
        for (const c of rows) row(`  ${kind} ${c.name || "(not allowed)"}`, `calls=${c.calls} errors=${c.errors} avg_ms=${c.avg_ms} max_ms=${c.max_ms}`);
      }
    }
    section(`tools (${usage.days} days)`);
    if (usage.tools.length === 0) lines.push("—");
    for (const u of usage.tools) {
      row([u.source, u.tool].filter(Boolean).join(" · "), `calls=${u.calls} failures=${list(u.failures, (f) => `${f.outcome}:${f.calls}`)} ${u.waits ? "waits=true" : `avg_ms=${u.avg_ms} max_ms=${u.max_ms}`} catalog_ms=${u.avg_catalog_ms} avg_bytes=${v(u.avg_bytes)} max_bytes=${v(u.max_bytes)} cut=${u.cut_calls}`);
    }
  }

  section("attention");
  const listed = problems.filter((problem) => !problem.named);
  if (listed.length === 0) lines.push("—");
  for (const problem of listed) {
    const values = Object.entries(problem.values ?? {}).map(([k, value]) => `${k}=${typeof value === "string" ? p(value) : value}`).join(" ");
    lines.push(`- ${problem.severity} ${problem.key.replace("settings.system.problem.", "")}${values ? ` (${values})` : ""}`);
  }

  for (const { file, entries } of logs ?? []) {
    section(`log ${file} (last errors and warnings)`);
    if (entries.length === 0) lines.push("—");
    for (const entry of entries) {
      const text = p(formatLogEntry(entry));
      lines.push(text.length > MAX_LOG_TEXT ? `${text.slice(0, MAX_LOG_TEXT)}…` : text);
    }
  }
  return `${lines.join("\n")}\n`;
}
