// Registro das linhas da aba Sistema: de qual grupo cada uma é, de qual variável `AV_*` vem, onde está a
// ajuda e que palavras a acham na busca da central de Configurações. A tela e a busca saem daqui.
import type { TFunction } from "i18next";
import type { AgentKind } from "@/api";
import { DOCS_URL } from "@/lib/setup-wizard";
import { matchesWords, normalizeSearch, searchWords } from "@/lib/settings-registry";

/** Os grupos da aba, na ordem em que aparecem. */
export const SYSTEM_GROUPS = [
  "clis", "daemon", "orchestration", "sessions", "connections", "plugins", "services", "automations", "benchmarks", "logs", "formats",
] as const;
export type SystemGroup = (typeof SYSTEM_GROUPS)[number];

/**
 * Uma linha da aba. `label` é chave do i18n; `name`, um nome próprio que não se traduz (CLIs).
 * `saved`: o valor também sai de configuração salva no app (benchmarks), então a falta
 * da variável não quer dizer "padrão".
 */
export type SystemField = {
  id: string;
  group: SystemGroup;
  label?: string;
  name?: string;
  env?: readonly string[];
  keywords?: string;
  /** A linha é de um agent só: aparece na página dele, em Agents, e não na aba Sistema. */
  agent?: AgentKind;
  /** Quando editável fora de Estado e diagnóstico, a visão das Configurações que a abre. */
  view?: string;
  /** Caminho dentro de `docs/`; sem ele vale o do grupo. */
  doc?: string;
  saved?: boolean;
};

const ENV = "referencia/ambiente.md";

/** A página de ajuda de cada grupo. */
export const GROUP_DOC: Record<SystemGroup, string> = {
  clis: "comecar/instalacao.md#clis-dos-agents",
  daemon: `${ENV}#endereço-armazenamento-e-segurança`,
  orchestration: `${ENV}#orquestração-fila-e-custos`,
  sessions: `${ENV}#sessão-viva`,
  connections: `${ENV}#conexões`,
  plugins: "conceitos/seguranca.md#sandbox-dos-plugins",
  services: `${ENV}#serviços`,
  automations: `${ENV}#programas-externos`,
  benchmarks: `${ENV}#programas-externos`,
  logs: "comecar/daemon-e-app.md#logs",
  formats: "referencia/configuracoes-do-app.md#sistema",
};

const f = (group: SystemGroup, id: string, label: string, env?: string | readonly string[], extra: Partial<SystemField> = {}): SystemField => ({
  id, group, label: `settings.system.${label}`, env: typeof env === "string" ? [env] : env, ...extra,
});

export const SYSTEM_FIELDS: readonly SystemField[] = [
  { id: "cli.claude_code", group: "clis", agent: "claude_code", name: "Claude Code", env: ["AV_CLAUDE_BIN"], keywords: "claude cli agent" },
  { id: "cli.codex", group: "clis", agent: "codex", name: "Codex", env: ["AV_CODEX_BIN"], keywords: "cli agent openai" },
  { id: "cli.omp", group: "clis", agent: "omp", name: "Oh My Pi", env: ["AV_OMP_BIN"], keywords: "omp cli agent" },
  { id: "cli.agy", group: "clis", agent: "agy", name: "Antigravity", env: ["AV_AGY_BIN"], keywords: "agy gemini cli agent" },
  { id: "tool.github", group: "clis", name: "GitHub", env: ["AV_GH_BIN"], keywords: "gh" },
  { id: "tool.azure_devops", group: "clis", name: "Azure DevOps", env: ["AV_AZ_BIN"], keywords: "az azure" },
  f("clis", "tool.editor", "toolEditor", "AV_EDITOR", { keywords: "code vscode" }),

  f("daemon", "status", "status", undefined, { keywords: "online offline conexão connection" }),
  f("daemon", "address", "address", "AV_ADDR", { keywords: "porta port" }),
  f("daemon", "machinesAddr", "machinesAddr", "AV_MACHINES_ADDR", { keywords: "máquinas machines computador rede remoto remote porta port", doc: "guias/outras-maquinas.md" }),
  f("daemon", "remoteCache", "remoteCache", "AV_REMOTE_CACHE_MB", { keywords: "máquinas machines conversas conversations espaço space limite limit", doc: "guias/outras-maquinas.md#com-a-máquina-fora-do-ar" }),
  f("daemon", "remoteCode", "remoteCode", "AV_REMOTE_CODE_MB", { keywords: "máquinas machines commits workflow pacote pack limite limit", doc: "guias/outras-maquinas.md#trocar-commits" }),
  f("daemon", "version", "version"),
  f("daemon", "process", "process", undefined, { keywords: "pid executável executable" }),
  f("daemon", "lifecycle", "lifecycle", undefined, { keywords: "embutido embedded" }),
  f("daemon", "startedAt", "startedAt"),
  f("daemon", "uptime", "uptime", undefined, { keywords: "uptime" }),
  f("daemon", "usage", "usage", undefined, { keywords: "memória memory cpu rss" }),
  f("daemon", "activeTasks", "activeTasks", undefined, { keywords: "fila queue processos processes" }),
  f("daemon", "database", "database", "AV_DB", { keywords: "sqlite banco" }),
  f("daemon", "dbSize", "dbSize"),
  f("daemon", "dbBackup", "dbBackup", "AV_DB_BACKUP", { keywords: "backup cópia copy restaurar restore", doc: "conceitos/armazenamento.md#cópia-antes-de-trocar-de-versão" }),
  f("daemon", "worktrees", "worktrees", "AV_WORKTREES"),
  f("daemon", "projectsDir", "projectsDir", "AV_PROJECTS", { keywords: "clonar clone git" }),
  f("daemon", "cloneHosts", "cloneHosts", "AV_CLONE_HOSTS", { keywords: "clonar clone git token servidor server" }),
  f("daemon", "skillsDir", "skillsDir", "AV_SKILLS_DIR"),
  f("daemon", "subscribers", "subscribers", undefined, { keywords: "websocket" }),
  f("daemon", "busLagged", "busLagged", undefined, { keywords: "resync websocket" }),

  f("orchestration", "mcp", "mcp", undefined, { keywords: "orquestração delegate" }),
  f("orchestration", "maxDepth", "maxDepth", "AV_MAX_DEPTH", { view: "system/limits", keywords: "limite delegar delegation limit" }),
  f("orchestration", "maxActive", "maxActive", "AV_MAX_SUBTASKS", { view: "system/limits", keywords: "limite fila paralelo queue parallel limit" }),
  f("orchestration", "maxTreeTasks", "maxTreeTasks", "AV_MAX_TREE_TASKS", { view: "system/limits", keywords: "limite delegar delegation limit" }),
  f("orchestration", "workRetries", "workRetries", "AV_WORK_RETRIES", { keywords: "plano supervisão retry" }),
  f("orchestration", "workCorrections", "workCorrections", "AV_WORK_CORRECTIONS", { keywords: "plano supervisão" }),
  f("orchestration", "workTimeout", "workTimeout", "AV_WORK_TIMEOUT_SECS", { keywords: "plano prazo timeout" }),
  f("orchestration", "workFallback", "workFallback", "AV_WORK_FALLBACK_PRESET", { keywords: "plano preset fallback" }),
  f("orchestration", "treeTasksWindow", "treeTasksWindow", "AV_TREE_TASKS_WINDOW_HOURS", { keywords: "janela window subtarefas" }),
  f("orchestration", "maxWatches", "maxWatches", "AV_MAX_WATCHES", { view: "system/limits", keywords: "watch esperar aviso acompanhar wait notify limite limit", doc: "guias/orquestracao.md#esperar-algo-que-não-foi-delegado" }),
  f("orchestration", "maxFindingWakes", "maxFindingWakes", "AV_MAX_FINDING_WAKES", { view: "system/limits", keywords: "achado revisão acordar aviso finding review wake limite limit", doc: "guias/orquestracao.md#avisos-e-achados-no-meio-do-trabalho" }),
  f("orchestration", "maxRunning", "maxRunning", "AV_MAX_RUNNING", { keywords: "fila queue" }),
  f("orchestration", "retryDelay", "retryDelay", "AV_RETRY_DELAY", { keywords: "retry tentativa", doc: "conceitos/ciclo-da-tarefa.md#tentativa-automática" }),
  f("orchestration", "autoPrune", "autoPrune", "AV_PRUNE_DAYS"),
  f("orchestration", "resumeInterrupted", "resumeInterrupted", "AV_RESUME_INTERRUPTED"),
  f("orchestration", "botRunsPerHour", "botRunsPerHour", "AV_BOT_RUNS_PER_HOUR"),
  f("orchestration", "assistantActionsPerHour", "assistantActionsPerHour", "AV_ASSISTANT_ACTIONS_PER_HOUR"),

  f("sessions", "liveSessions", "liveSessions", "AV_LIVE_SESSIONS"),
  f("sessions", "liveIdle", "liveIdle", "AV_LIVE_IDLE_SECS"),
  f("sessions", "liveBackground", "liveBackground", "AV_LIVE_BACKGROUND_SECS"),
  f("sessions", "permissionTimeout", "permissionTimeout", "AV_PERMISSION_TIMEOUT_SECS", { keywords: "permissão ask aprovação", doc: "referencia/autonomia.md" }),
  f("sessions", "claudePlanTools", "claudePlanTools", "AV_CLAUDE_PLAN_TOOLS", { agent: "claude_code", keywords: "plano plan" }),
  f("sessions", "agentPlan", "agentPlan", "AV_AGENT_PLAN", { keywords: "plano plan passos steps", doc: "guias/app/tarefa.md#plano-do-agent" }),
  f("sessions", "codexReasoning", "codexReasoning", "AV_CODEX_REASONING_SUMMARY", { agent: "codex", keywords: "raciocínio pensamento reasoning thinking codex", doc: "guias/app/tarefa.md#raciocínio-do-codex" }),
  f("sessions", "claudeThinking", "claudeThinking", "AV_CLAUDE_THINKING_SUMMARY", { agent: "claude_code", keywords: "raciocínio pensamento reasoning thinking claude", doc: "guias/app/tarefa.md#raciocínio-do-claude-code" }),
  f("sessions", "conversationLinks", "conversationLinks", "AV_CONVERSATION_LINKS", { keywords: "github pull request pr issue", doc: "guias/app/tarefa.md#prs-e-issues-da-conversa" }),
  f("sessions", "siblingNotes", "siblingNotes", "AV_SIBLING_NOTES", { keywords: "irmãs subtarefas avisos siblings notices", doc: "guias/orquestracao.md#entre-subtarefas" }),
  f("sessions", "agentQuestions", "agentQuestions", "AV_AGENT_QUESTIONS", { keywords: "perguntas questions", doc: "guias/app/tarefa.md#perguntas-do-agent" }),
  f("sessions", "panelFixes", "panelFixes", "AV_PANEL_FIXES", { keywords: "painel painéis panel spec", doc: "referencia/paineis.md" }),
  f("sessions", "toolOutput", "toolOutput", "AV_TOOL_OUTPUT_CHARS"),
  f("sessions", "sessionScan", "sessionScan", "AV_SESSION_SCAN_SECS", { doc: `${ENV}#sessões-locais-e-contas` }),
  f("sessions", "sessionWatch", "sessionWatch", "AV_SESSION_WATCH_SECS", { doc: `${ENV}#sessões-locais-e-contas` }),
  f("sessions", "claudeHomes", "claudeHomes", "AV_CLAUDE_HOMES", { agent: "claude_code", keywords: "contas accounts", doc: `${ENV}#sessões-locais-e-contas` }),
  f("sessions", "limitsDir", "limitsDir", "AV_LIMITS_DIR", { keywords: "statusline", doc: "guias/statusline.md" }),

  f("connections", "credentialTtl", "credentialTtl", "AV_CREDENTIAL_TTL_SECS", { keywords: "credencial credential", doc: "guias/conexoes.md#credencial" }),
  f("connections", "stdioIdle", "stdioIdle", "AV_STDIO_IDLE_SECS", { keywords: "mcp stdio" }),

  f("plugins", "pluginSandbox", "pluginSandbox", "AV_BWRAP_BIN", { keywords: "bubblewrap bwrap sandbox" }),
  f("plugins", "pluginsDir", "pluginsDir", "AV_PLUGINS_DIR", { doc: "guias/plugins.md" }),
  f("plugins", "pluginCounts", "pluginCounts", undefined, { keywords: "plugins bloqueados blocked", doc: "guias/plugins.md" }),

  f("services", "shell", "shell", "AV_SHELL", { keywords: "terminal powershell bash" }),
  f("services", "runningServices", "runningServices"),
  f("services", "terminals", "terminals", undefined, { keywords: "pty" }),
  f("services", "serviceStop", "serviceStop", "AV_SERVICE_STOP_SECS", { keywords: "sigkill sigterm" }),
  f("services", "serviceHealth", "serviceHealth", "AV_SERVICE_HEALTH_SECS"),
  f("services", "taskServicesMax", "taskServicesMax", "AV_TASK_SERVICES_MAX"),
  f("services", "jdkDirs", "jdkDirs", "AV_JDK_DIRS", { keywords: "java jdk" }),

  f("automations", "schedules", "schedules", "AV_SCHEDULES", { keywords: "agendamentos cron", doc: "guias/app/agendamentos.md" }),
  f("automations", "workWatch", "workWatch", "AV_WORK_WATCH_SECS", { keywords: "work items" }),
  f("automations", "botPrWatch", "botPrWatch", "AV_BOT_PR_WATCH_SECS", { keywords: "bots pr pull request" }),
  f("automations", "taskPrWatch", "taskPrWatch", "AV_TASK_PR_WATCH_SECS", { keywords: "pull request pr" }),
  f("automations", "idleWatch", "idleWatch", "AV_IDLE_WATCH_FACTOR", { keywords: "vigia watch ausente away github" }),
  f("automations", "repoStatusCache", "repoStatusCache", "AV_REPO_STATUS_SECS", { keywords: "github cache" }),

  f("benchmarks", "benchmarks", "benchmarks", ["AV_BENCHMARKS_TTL_HOURS"], {
    keywords: "artificial analysis", saved: true, doc: `${ENV}#programas-externos`,
  }),

  f("logs", "logs", "logs.recent", undefined, { keywords: "log registro erro error falha crash travou freeze depurar debug suporte" }),
  f("logs", "logDir", "logDir", undefined, { keywords: "log pasta folder arquivo file" }),
  f("logs", "logFilter", "logFilter", "AV_LOG", { keywords: "log nível level debug depurar RUST_LOG" }),
  f("logs", "logMax", "logMax", "AV_LOG_MB", { keywords: "log tamanho size rotação rotation" }),

  f("formats", "formats", "formats", undefined, { keywords: "log parser jsonl unknown desconhecidas" }),
];

const byId = new Map(SYSTEM_FIELDS.map((field) => [field.id, field]));

export function systemField(id: string): SystemField | undefined {
  return byId.get(id);
}

/** O alvo que a busca passa para a aba (`system:<id>`) e o id que sai dele. */
export const systemTarget = (id: string) => `system:${id}`;
export const systemTargetId = (target: string | undefined) =>
  target?.startsWith("system:") ? target.slice("system:".length) : undefined;

export function fieldLabel(field: SystemField, t: TFunction): string {
  return field.name ?? t(field.label ?? field.id);
}

/** O endereço da ajuda de uma linha (a página do grupo, se a linha não tiver a própria). */
export function fieldDoc(field: SystemField): string {
  return `${DOCS_URL}/${field.doc ?? GROUP_DOC[field.group]}`;
}

/** `app`: salvo no app; só as linhas editáveis sabem dizer. */
export type FieldOrigin = "env" | "default" | "saved" | "app";

/**
 * De onde vem o valor, quando dá para dizer com segurança: `env` (alguma variável da linha está definida),
 * `default` (nenhuma está, e o valor não sai de configuração salva) ou `undefined` (linha sem variável ou com
 * configuração salva no app).
 */
export function fieldOrigin(field: SystemField, envSet: readonly string[] | undefined): FieldOrigin | undefined {
  if (!field.env?.length || !envSet) return field.saved ? "saved" : undefined;
  if (field.env.some((name) => envSet.includes(name))) return "env";
  return field.saved ? "saved" : "default";
}

/** As linhas que a busca acha: rótulo, variável, palavras-chave e o nome do grupo. Mesma regra da central. */
export function searchSystemFields(query: string, t: TFunction): SystemField[] {
  const words = searchWords(query);
  if (words.length === 0) return [];
  return SYSTEM_FIELDS.filter((field) =>
    matchesWords(words, normalizeSearch([
      fieldLabel(field, t), field.env?.join(" ") ?? "", field.keywords ?? "", t(`settings.system.group.${field.group}`),
    ].join(" "))));
}
