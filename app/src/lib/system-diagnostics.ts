// Regras puras da aba Sistema: o estado da conexão com o daemon, os problemas da lista "Atenção", o gasto
// das últimas 24 h, a contagem dos plugins, os textos de duração e o relatório do "Copiar diagnóstico".
// A tela só mostra o que sai daqui.
import type { TFunction } from "i18next";
import {
  ApiError,
  type AgentInfo,
  type AgentKind,
  type DaemonHealth,
  type PluginInfo,
  type SystemInfo,
  type SystemTools,
  type ToolBinary,
  type ToolCheck,
} from "@/api";
import { span } from "@/lib/format";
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

// --------------------------------------------------------------------------------------------- gasto

export type Spending =
  | { kind: "unknown" }
  | { kind: "unavailable"; reason?: string }
  | { kind: "uncapped"; spent: number }
  | { kind: "capped"; spent: number; max: number; remaining: number; percent: number };

/**
 * Gasto das tarefas criadas nas últimas 24 h e o que sobra do teto. `null` do daemon é "não deu para ler",
 * diferente de zero; o `/health`, relido a toda hora, vence o `/system`.
 */
export function spending(health: DaemonHealth | undefined, system: SystemInfo | undefined): Spending {
  const source = health && health.spent_last_day !== undefined ? health : system;
  const value = source?.spent_last_day;
  if (value === undefined) return { kind: "unknown" };
  if (value === null) return { kind: "unavailable", reason: source?.spent_last_day_error ?? undefined };
  const max = system?.limits.max_daily_cost;
  if (max == null || max <= 0) return { kind: "uncapped", spent: value };
  return { kind: "capped", spent: value, max, remaining: Math.max(0, max - value), percent: (value / max) * 100 };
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
}

export interface ProblemInput {
  system?: SystemInfo;
  health?: DaemonHealth;
  agents?: readonly AgentInfo[];
  /** As CLIs cujo `--version` falhou. */
  versionErrors?: readonly AgentKind[];
  tools?: SystemTools;
  plugins?: readonly PluginInfo[];
}

/** Executável pedido numa variável que não existe: o caminho configurado está errado. */
const brokenEnv = (binary: Pick<ToolBinary, "source" | "path"> | Pick<ToolCheck, "source" | "path">) =>
  binary.source === "env" && !binary.path;

export function systemProblems({ system, health, agents, versionErrors, tools, plugins }: ProblemInput): Problem[] {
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
    if (brokenEnv(tool)) add(field, "error", "toolConfigured", { name: tool.binary, env: tool.env_var ?? "", path: tool.requested ?? "" });
    else if (tool.path && !tool.account && tool.error) add(field, "warning", "toolLogin", { name: tool.binary });
    if (tool.path && tool.provider === "azure_devops" && !tool.extension) add(field, "warning", "azExtension");
  }
  if (tools && !tools.editor.path) add("tool.editor", "warning", "editorMissing", { command: tools.editor.command });
  if (tools?.ai_memory && brokenEnv(tools.ai_memory)) {
    add("tool.ai_memory", "error", "toolConfigured", { name: "ai-memory", env: tools.ai_memory.env_var, path: tools.ai_memory.requested });
  }

  const sandbox = system?.plugin_sandbox;
  if (sandbox && !sandbox.available && sandbox.kind !== "unsupported") add("pluginSandbox", "warning", "sandbox");
  if (plugins?.length) {
    const counts = pluginCounts(plugins);
    if (counts.failed) add("pluginCounts", "warning", "pluginsFailed", { count: counts.failed });
    if (counts.blocked) add("pluginCounts", "warning", "pluginsBlocked", { count: counts.blocked });
  }

  const spent = spending(health, system);
  if (spent.kind === "unavailable") add("maxDailyCost", "warning", "spentUnavailable");
  if (spent.kind === "capped" && spent.percent >= 100) add("maxDailyCost", "error", "spentCap");
  else if (spent.kind === "capped" && spent.percent >= 80) add("maxDailyCost", "warning", "spentNear", { percent: Math.round(spent.percent) });

  if (health?.bus_lagged) add("busLagged", "warning", "busLagged", { count: health.bus_lagged });
  if (health?.unknown_lines) add("formats", "warning", "unknownLines", { count: health.unknown_lines });
  if (system?.benchmarks?.key_configured && system.benchmarks.stale) add("benchmarks", "warning", "benchmarksStale");

  return out.sort((a, b) => (a.severity === b.severity ? 0 : a.severity === "error" ? -1 : 1));
}

/** Os grupos que têm algum problema: abrem sozinhos. */
export const problemGroups = (problems: readonly Problem[]) => [...new Set(problems.map((p) => p.group))];

// ---------------------------------------------------------------------------------------- relatório

export interface ReportInput extends ProblemInput {
  connection: Connection;
  problems: readonly Problem[];
  /** Versão que cada CLI informou. */
  versions?: Partial<Record<AgentKind, string>>;
  now: Date;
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
 * credencial, conta logada, valor de variável de ambiente ou o objeto inteiro de uma resposta. Com
 * `hidePaths`, a pasta do usuário vira `~`.
 */
export function diagnosticReport(input: ReportInput, { hidePaths }: { hidePaths: boolean }): string {
  const { system, health, agents, versions, versionErrors, tools, plugins, connection, problems, now } = input;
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
    row("platform_native_integrations", v(system.native_integrations));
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
      ["max_cost", l.max_cost], ["max_running", l.max_running], ["max_daily_cost", l.max_daily_cost],
      ["retry_delay_secs", l.retry_delay_secs], ["prune_days", l.prune_days], ["resume_interrupted", l.resume_interrupted],
      ["github_status_secs", l.github_status_secs], ["live_sessions", l.live_sessions], ["live_idle_secs", l.live_idle_secs],
      ["live_background_secs", l.live_background_secs], ["permission_timeout_secs", l.permission_timeout_secs],
      ["bot_runs_per_hour", l.bot_runs_per_hour], ["assistant_actions_per_hour", l.assistant_actions_per_hour],
    ] as const) row(key, v(value));
    for (const [key, value] of [
      ["session_scan_secs", system.session_scan_secs], ["session_watch_secs", system.session_watch_secs],
      ["work_watch_secs", system.work_watch_secs], ["docbot_watch_secs", system.docbot_watch_secs],
      ["task_pr_watch_secs", system.task_pr_watch_secs], ["schedules_enabled", system.schedules_enabled],
      ["service_stop_secs", system.service_stop_secs], ["service_health_secs", system.service_health_secs],
      ["task_services_max", system.task_services_max], ["credential_ttl_secs", system.credential_ttl_secs],
      ["stdio_idle_secs", system.stdio_idle_secs], ["tool_output_chars", system.tool_output_chars],
      ["claude_plan_tools", system.claude_plan_tools],
    ] as const) row(key, v(value));
    const spent = spending(health, system);
    row("spent_last_day", spent.kind === "unknown" ? "—" : spent.kind === "unavailable" ? "unavailable" : spent.spent.toFixed(2));

    section("plugins");
    const sandbox = system.plugin_sandbox;
    if (sandbox?.available) row("sandbox", `${p(sandbox.tool)} (${sandbox.version})`);
    else if (sandbox) row("sandbox", `unavailable (${v(sandbox.kind)}): ${p(sandbox.reason)}`);
    row("bwrap_bin", p(system.bwrap_bin));
    if (plugins) {
      const counts = pluginCounts(plugins);
      row("plugins", `${counts.total} total · ${counts.active} active · ${counts.blocked} blocked · ${counts.failed} failed`);
    }

    section("journal");
    if (system.live_narration) row("live_narration", system.live_narration.base_url ? `on · ${system.live_narration.model}` : "off");
    if (system.journal) {
      const provider = system.journal.provider;
      row("journal_provider", `${provider.kind} · ${provider.model ?? "—"} · external=${provider.external}`);
      row("journal_speech_days", String(system.journal.speech_days));
    }
    if (system.benchmarks) {
      const b = system.benchmarks;
      row("benchmarks", `tier=${b.tier} key=${b.key_configured ? v(b.key_source) : "none"} cached=${b.cached_models} stale=${b.stale} fetched_at=${v(b.fetched_at)} ttl_hours=${b.ttl_hours}`);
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
      row(tool.binary, `source=${v(tool.source)} requested=${p(tool.requested)} path=${p(tool.path)} version=${v(tool.version)} logged_in=${!!tool.account}${tool.provider === "azure_devops" ? ` extension=${v(tool.extension)}` : ""}`);
    }
    row("editor", `source=${v(tools.editor.source)} requested=${p(tools.editor.requested ?? tools.editor.command)} path=${p(tools.editor.path)}`);
    if (tools.ai_memory) row("ai-memory", `source=${tools.ai_memory.source} requested=${p(tools.ai_memory.requested)} path=${p(tools.ai_memory.path)}`);
  }

  section("attention");
  if (problems.length === 0) lines.push("—");
  for (const problem of problems) {
    const values = Object.entries(problem.values ?? {}).map(([k, value]) => `${k}=${typeof value === "string" ? p(value) : value}`).join(" ");
    lines.push(`- ${problem.severity} ${problem.key.replace("settings.system.problem.", "")}${values ? ` (${values})` : ""}`);
  }
  return `${lines.join("\n")}\n`;
}
