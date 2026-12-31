// O que não está bem, como o daemon diz (`GET /api/problems`). As regras ficam no core (`crates/core/src/problems.rs`, ADR 0110).
// Aqui só fica onde cada problema aparece no app: a linha da aba Sistema, a página das Configurações e o que vale um aviso no
// botão do cabeçalho.
import type { TFunction } from "i18next";
import type { AgentInfo, AgentKind, CliLink, PluginInfo, Problem, ProblemSeverity } from "@/api";
import type { SettingsSection } from "@/lib/settings-registry";
import { systemField, systemTarget, type SystemGroup } from "@/lib/system-fields";

/** Um problema do próprio agent-vision. A tarefa que falhou tem o lugar dela: a conversa, o Início e "Aguardando você". */
export type SystemProblem = Exclude<Problem, { kind: "task_failed" }>;
export const isSystemProblem = (problem: Problem): problem is SystemProblem => problem.kind !== "task_failed";

/** A linha da aba Sistema (`SYSTEM_FIELDS`) com o detalhe. */
export function problemField(problem: SystemProblem): string {
  switch (problem.kind) {
    case "no_cli": return "cli.claude_code";
    case "cli_configured": case "cli_version": case "cli_login": return `cli.${problem.agent}`;
    case "tool_configured": case "tool_login": return `tool.${problem.provider}`;
    case "editor_missing": return "tool.editor";
    case "sandbox": return "pluginSandbox";
    case "plugins_failed": case "plugins_blocked": case "plugin_usage": return "pluginCounts";
    case "bus_lagged": return "busLagged";
    case "unknown_lines": return "formats";
    case "benchmarks_stale": return "benchmarks";
  }
}

/** O grupo da aba Sistema. O serviço sem linha própria (de um plugin de fora) fica com as ferramentas externas. */
export const problemGroup = (problem: SystemProblem): SystemGroup => systemField(problemField(problem))?.group ?? "clis";

/** Os grupos que têm algum problema: abrem sozinhos. */
export const problemGroups = (problems: readonly SystemProblem[]) => [...new Set(problems.map(problemGroup))];

/** A página das Configurações onde ele se resolve. */
export function problemPage(problem: SystemProblem): string {
  switch (problem.kind) {
    case "no_cli": return "models";
    case "cli_configured": case "cli_version": case "cli_login": return `models/${problem.agent}`;
    case "tool_configured": case "tool_login": return "extensions/providers";
    case "plugins_failed": case "plugins_blocked": case "plugin_usage": return "extensions/plugins";
    default: return "system/diagnostics";
  }
}

/** O pedido de `app.settings` que abre o lugar do problema: a linha dele ou, sem uma, a página. */
export function problemTarget(problem: SystemProblem) {
  const field = problemField(problem);
  return systemField(field) ? { field: systemTarget(field) } : { tab: problemPage(problem) };
}

export function problemText(t: TFunction, problem: SystemProblem): string {
  const key = `settings.system.problem.${problem.kind}`;
  switch (problem.kind) {
    case "plugins_failed": case "plugins_blocked":
      return t(key, { count: problem.plugins.length, names: problem.plugins.join(", ") });
    case "plugin_usage": {
      const { problem: found } = problem;
      const reason = found.kind === "failing" ? found.outcome : found.kind === "limit_low" ? "limitLow" : "unstable";
      return t(key, { name: problem.name, reason, crashes: found.kind === "unstable" ? found.crashes : undefined });
    }
    default: return t(key, { ...problem });
  }
}

export interface SettingsAttention {
  /** Aviso discreto no botão de Configurações do cabeçalho: só o que afeta o que o usuário usa. */
  header: { severity: ProblemSeverity; count: number } | null;
  /** Severidade mais forte por área na barra lateral das Configurações. */
  areas: Partial<Record<SettingsSection, ProblemSeverity>>;
  /** Severidade mais forte por subitem (`models/<agent>`, `extensions/plugins`, `extensions/providers`, `system/diagnostics`). */
  topics: Partial<Record<string, ProblemSeverity>>;
}

function cliLinkNeedsAttention(cli: CliLink): boolean {
  if (!cli.linked) return cli.available;
  return !cli.command_found || cli.skill === "outdated" || cli.skill === "missing";
}

/** Se o problema atrapalha algo em uso. Os outros só aparecem para quem abre as Configurações. */
function inUse(problem: SystemProblem, defaultAgent: AgentKind | undefined, pluginsOn: boolean): boolean {
  switch (problem.kind) {
    case "no_cli": case "cli_configured": case "tool_configured": case "tool_login": return true;
    case "plugins_failed": case "plugins_blocked": case "plugin_usage": return true;
    case "cli_version": return problem.agent === defaultAgent;
    case "sandbox": return pluginsOn;
    // A CLI que se diz sem login pode funcionar com uma chave própria: a tarefa que falhar por isso avisa.
    default: return false;
  }
}

/** Onde há problemas nas Configurações, sem gerar ruído: o cabeçalho do app só avisa o que está em uso. */
export function settingsAttention({ problems = [], defaultAgent, agents, cliLinks, plugins }: {
  problems?: readonly Problem[];
  defaultAgent?: AgentKind;
  agents?: readonly AgentInfo[];
  cliLinks?: readonly CliLink[];
  plugins?: readonly PluginInfo[];
}): SettingsAttention {
  const out: SettingsAttention = { header: null, areas: {}, topics: {} };
  const mark = (page: string, severity: ProblemSeverity, header: boolean) => {
    const area = page.split("/")[0] as SettingsSection;
    if (severity === "error" || !out.areas[area]) out.areas[area] = severity;
    if (page !== area && (severity === "error" || !out.topics[page])) out.topics[page] = severity;
    if (header) out.header = { severity: out.header?.severity === "error" ? "error" : severity, count: (out.header?.count ?? 0) + 1 };
  };
  const pluginsOn = plugins?.some((plugin) => plugin.status === "enabled") ?? false;
  for (const problem of problems) {
    if (isSystemProblem(problem)) mark(problemPage(problem), problem.severity, inUse(problem, defaultAgent, pluginsOn));
  }
  // A CLI padrão do app que não está na máquina: o daemon não sabe da escolha, e faltar, para ele, não é problema.
  const missing = agents?.find((agent) => agent.kind === defaultAgent && !agent.available && agent.source !== "env");
  if (missing && agents?.some((agent) => agent.available)) mark(`models/${missing.kind}`, "error", true);
  for (const cli of cliLinks ?? []) if (cliLinkNeedsAttention(cli)) mark(`models/${cli.agent}`, "warning", false);
  return out;
}
