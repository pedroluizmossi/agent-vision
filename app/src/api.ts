import type { ConversationEvent, LocalSession, SessionList, SessionSearchHit } from "@/lib/sessions";
import i18next from "i18next";

// Espelha os tipos de crates/core/src/model.rs.

export type AgentKind = "claude_code" | "codex" | "omp";
export type Autonomy = "read_only" | "edit" | "full";
export type TaskStatus = "queued" | "running" | "completed" | "failed" | "cancelled";

export interface TaskSpec {
  agent: AgentKind;
  prompt: string;
  cwd: string;
  role?: string | null;
  model?: string | null;
  /** Esforço de raciocínio (`low`, `high`...). Vazio usa o padrão da CLI. */
  effort?: string | null;
  autonomy: Autonomy;
  /** Roda numa worktree e branch próprias, sem tocar na pasta do projeto. */
  isolated?: boolean;
  /** Issue ou work item de onde a tarefa saiu. */
  source?: WorkItemRef | null;
  /** Preset de onde a tarefa sai; o daemon copia dele a função, as instruções e os limites. */
  preset_id?: string | null;
  instructions?: string | null;
  /** Presets para os quais a tarefa pode delegar. Ausente: livre; vazio: não delega. */
  delegates_to?: string[] | null;
  max_cost_usd?: number | null;
  /** Só começa quando esta tarefa terminar com sucesso; se ela falhar, esta é cancelada. */
  after?: string | null;
  /** Agendada: espera na fila até este horário (RFC 3339). */
  start_at?: string | null;
  /** Com `start_at`: ao começar, agenda a próxima para o dia seguinte. */
  repeat_daily?: boolean;
  /** Reenvios automáticos que ainda restam se falhar (0 a 3). */
  auto_retry?: number;
  /** Tempo máximo de cada turno, em segundos. */
  timeout_secs?: number | null;
  /** Preset que revisa o diff da worktree quando a tarefa conclui (subtarefa só leitura). */
  review_with?: string | null;
  /** Critérios de aceite: vão para as instruções do agent e para a revisão automática. */
  criteria?: string[];
  /** Conversa do painel inferior: fica fora do quadro e das listas até virar tarefa. */
  chat?: boolean;
  /** Conta do Claude Code (nome da pasta de configuração, como `claude-work`); vazio: a do daemon. */
  account?: string | null;
}

export type IntegrationProvider = "github" | "azure_devops";

/** Espelha `WorkItemRef` (crates/core/src/model.rs). */
export interface WorkItemRef {
  provider: IntegrationProvider;
  id: string;
  title: string;
  url: string;
}

/** Espelha `WorkItem` (crates/core/src/integrations.rs). */
export interface WorkItem {
  provider: IntegrationProvider;
  id: string;
  title: string;
  /** Tipo no Azure DevOps (`Bug`, `User Story`); `null` no GitHub. */
  kind: string | null;
  state: string | null;
  url: string;
  labels: string[];
  assignees: string[];
  updated_at: string | null;
  /** Coluna do board (Azure Boards). */
  column?: string | null;
  /** Só vem ao buscar um item; a lista não traz. */
  body: string | null;
}

/** Nível do backlog do Azure Boards (categoria de work item). */
export type BacklogLevel = "all" | "requirements" | "features" | "epics";

/** Espelha `IntegrationSettings` (crates/core/src/integrations.rs). */
export interface IntegrationSettings {
  github: { enabled: boolean; assigned_to_me: boolean };
  azure_devops: {
    enabled: boolean;
    /** URL da organização; vazio usa o remote do git, se for do Azure DevOps. */
    organization: string;
    project: string;
    /** Time cujo board vale; vazio = o projeto inteiro. */
    team: string;
    backlog: BacklogLevel;
    assigned_to_me: boolean;
    current_sprint: boolean;
  };
}

export interface CliStatus {
  provider: IntegrationProvider;
  binary: string;
  path: string | null;
}

export interface ConnectionTest {
  /** Conta logada (GitHub). */
  account: string | null;
  /** Itens encontrados com a configuração (Azure DevOps). */
  items: number | null;
}

/** Uma fonte de itens que vale para um projeto. */
export interface IntegrationInfo {
  provider: IntegrationProvider;
  /** `dono/repo` ou `org/projeto/time`. */
  label: string;
  url: string;
  binary: string;
  /** A CLI (`gh`, `az`) foi encontrada pelo daemon. */
  available: boolean;
}

export type WorktreeState = "active" | "merged" | "discarded";

export interface TaskWorktree {
  repo: string;
  name: string;
  path: string;
  /** Pasta onde o agent roda, dentro da worktree. */
  dir: string;
  branch: string;
  base: string;
  commit: string | null;
  state: WorktreeState;
}

export type FileChange = "added" | "modified" | "deleted" | "renamed";

export interface FileDiff {
  path: string;
  old_path: string | null;
  change: FileChange;
  additions: number;
  deletions: number;
  binary: boolean;
  truncated: boolean;
  patch: string;
}

export interface TaskReview {
  files: FileDiff[];
  omitted: number;
  additions: number;
  deletions: number;
  /** Branch do projeto que recebe o merge; `null` com HEAD destacado. */
  target_branch: string | null;
}

export interface TaskFileListing {
  entries: { name: string; directory: boolean }[];
  truncated: boolean;
}

export interface TaskFile {
  text: string;
  revision: string;
}

export interface Task extends TaskSpec {
  id: string;
  status: TaskStatus;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  exit_code: number | null;
  session_id: string | null;
  cost_usd: number | null;
  /** `cost_usd` foi calculado pelos tokens (o Codex não informa custo). */
  cost_estimated?: boolean;
  /** Quanto os turnos feitos num plano por assinatura custariam pela API; não é gasto. */
  api_equivalent_usd?: number | null;
  /** Modelo que a CLI disse ter usado (pode diferir de `model`, vazio quando vale o padrão da CLI). */
  model_used?: string | null;
  summary: string | null;
  retry_of: string | null;
  turns: number;
  worktree?: TaskWorktree | null;
  /** Tarefa que delegou esta pelas ferramentas de orquestração. */
  parent_id?: string | null;
  /** Tarefa do usuário no topo da árvore; vazio quando esta é a raiz. */
  root_id?: string | null;
  /** Causa provável da falha, lida nos erros da CLI. */
  failure?: FailureKind | null;
  /** Tokens somados dos turnos, quando a CLI informa. */
  tokens?: { input: number; output: number; cached?: number; cache_write?: number } | null;
  /** Tokens e custo informado pela CLI por modelo, somados dos turnos (espelha `ModelUsage`). */
  usage_by_model?: ModelUsage[];
  /** Interrompida porque o daemon parou com ela rodando; dá para continuar a sessão. */
  interrupted?: boolean;
  /** Por que a tarefa na fila ainda não começou (espelha `WaitReason`). */
  waiting?: "schedule" | "dependency" | "slot" | "paused" | null;
  /** Fixada pelo usuário; aparece primeiro na lateral. */
  pinned?: boolean;
  /** Anotações do usuário (não vão para o agent). */
  notes?: string;
  /** Etiquetas do usuário, já normalizadas pelo daemon (minúsculas, sem repetir). */
  labels?: string[];
}

/** Uso de uma tarefa num modelo (`Task.usage_by_model`). */
export interface ModelUsage {
  /** Vazio quando a CLI não disse o modelo. */
  model: string;
  tokens: { input: number; output: number; cached?: number; cache_write?: number };
  /** Custo que a CLI informou nesses turnos (Claude Code, Oh My Pi); ausente no Codex. */
  reported_usd?: number | null;
  turns: number;
}

/** O que `POST /tasks/{id}/annotate` aceita; campos ausentes não mudam. */
export interface AnnotateBody {
  pinned?: boolean;
  notes?: string;
  labels?: string[];
}

/** Uma etiqueta em uso e quantas tarefas a têm (`GET /labels`). */
export interface LabelCount {
  label: string;
  count: number;
}

export type EventKind =
  | { type: "status"; status: TaskStatus }
  | { type: "user_message"; text: string }
  | { type: "session_started"; session_id: string; model: string | null }
  | { type: "message"; text: string }
  | { type: "thinking"; text: string }
  | { type: "tool_call"; id: string | null; name: string; input: unknown }
  | { type: "tool_result"; id: string | null; output: string; is_error: boolean }
  | {
      type: "result";
      text: string | null;
      is_error: boolean;
      cost_usd: number | null;
      duration_ms: number | null;
    }
  | { type: "stderr"; line: string }
  | { type: "raw"; line: string }
  | { type: "error"; message: string };

export type TaskEvent = EventKind & { task_id: string; seq: number; ts: string };

/** Sessão local citada num aviso do WebSocket; `root` é o ancestral da lista de uma sessão filha. */
export interface SessionRef {
  agent: AgentKind;
  id: string;
  root?: string | null;
}

export type BusMessage =
  | { kind: "task_updated"; data: Task }
  | { kind: "task_event"; data: TaskEvent }
  | { kind: "task_deleted"; data: string }
  | { kind: "projects_changed" }
  | { kind: "presets_changed" }
  | { kind: "templates_changed" }
  | { kind: "limits_updated"; data: AgentLimits }
  /** Sessões locais que ganharam conteúdo na última passada do indexador. */
  | { kind: "sessions_changed"; data: SessionRef[] }
  /** O cliente perdeu mensagens; `seqs` traz o último evento gravado de cada tarefa ativa. */
  | { kind: "resync"; data?: { seqs: Record<string, number> } };

export interface Project {
  id: string;
  name: string;
  path: string;
  created_at: string;
  /** Contexto fixo que vai como instrução para toda tarefa nova do projeto. */
  instructions?: string;
  /** O que o Delegar escolhe sozinho ao selecionar o projeto (espelha `ProjectDefaults`). */
  defaults?: ProjectDefaults;
  /** Pausado: tarefas novas do usuário esperam na fila até retomar. */
  paused?: boolean;
}

export interface ProjectDefaults {
  agent?: AgentKind | null;
  preset_id?: string | null;
  autonomy?: Autonomy | null;
  isolated?: boolean | null;
  /** Teto de gasto do projeto nas últimas 24 h, em dólares. */
  max_daily_cost?: number | null;
}

export type TaskCounts = Record<TaskStatus, number> & {
  /** Concluídas com a worktree aberta, à espera de merge. Já entram em `completed`. */
  review: number;
};

/** Recorte de `GET /tasks` e `GET /tasks/counts` (`status` e `review` só valem na lista). */
export interface TaskFilter {
  /** Id do projeto, ou `"none"` para as tarefas fora de todos os projetos. */
  project?: string;
  agent?: AgentKind;
  status?: TaskStatus;
  /** `true`: só as que aguardam revisão; `false`: sem elas. */
  review?: boolean;
  q?: string;
  /** ISO 8601: esconde as tarefas paradas que terminaram antes. */
  since?: string;
  /** Só tarefas com esta etiqueta. */
  label?: string;
  /** Chats do painel: `true` só eles, `"all"` junto com as tarefas. Ausente: ficam de fora. */
  chat?: boolean | "all";
  /** `true`: só as tarefas principais (sem `parent_id`). Daemon antigo ignora e traz todas. */
  roots?: boolean;
}

function filterParams(filter: TaskFilter, params = new URLSearchParams()) {
  for (const [key, value] of Object.entries(filter)) {
    if (value !== undefined && value !== "") params.set(key, String(value));
  }
  return params;
}

export interface ModelInfo {
  /** Valor passado para `--model`. */
  id: string;
  name: string;
  description: string | null;
  provider: string | null;
  default: boolean;
  /** Níveis de esforço aceitos, do menor ao maior. Vazio: a CLI não informou. */
  efforts: string[];
  default_effort: string | null;
  /** Preço em dólares por milhão de tokens, quando a CLI informa. */
  price?: ModelPrice | null;
}

export interface ModelPrice {
  input: number;
  output: number;
  cached?: number | null;
  cache_write?: number | null;
}

export interface GitCommit {
  id: string;
  short_id: string;
  summary: string;
  author: string;
  time: string;
}

export interface GitInfo {
  root: string;
  branch: string | null;
  head: GitCommit | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  staged: number;
  unstaged: number;
  untracked: number;
  conflicted: number;
}

export type CiState = "success" | "failure" | "pending" | "none";

export interface RepoStatus {
  project_id: string;
  repo: string;
  url: string;
  default_branch: string | null;
  ci: CiState;
  ci_url: string | null;
  open_prs: number;
  my_prs: number;
  my_prs_failing: number;
  review_requested: number;
  open_issues: number;
  pushed_at: string | null;
  error: string | null;
}

export interface ProjectRepoStatus {
  project: Project;
  git: GitInfo | null;
  github: RepoStatus;
}

/** O que se edita num preset de agent. Espelha `PresetInput` do daemon. */
export interface PresetInput {
  /** Único, sem diferenciar maiúsculas; não pode ser o nome de um agent. */
  name: string;
  /** Quando usar: é o que um agent orquestrador lê para escolher. */
  description: string;
  agent: AgentKind;
  model: string | null;
  effort: string | null;
  autonomy: Autonomy;
  isolated: boolean;
  instructions: string;
  /** Ids dos presets que este pode chamar. Vazio: não delega. */
  delegates_to: string[];
  max_cost_usd: number | null;
}

export interface Preset extends PresetInput {
  id: string;
  created_at: string;
  updated_at: string;
}

/** Como o daemon está rodando (`GET /system`). */
export interface SystemInfo {
  version: string;
  addr: string;
  pid: number;
  /** `av` quando sobe por `av daemon`; o binário do app quando é o daemon embutido. */
  executable: string | null;
  started_at: string;
  db_path: string;
  worktrees: string;
  /** Endpoint MCP de orquestração, sem o id da tarefa. */
  mcp_url: string | null;
  limits: {
    max_depth: number;
    max_active: number;
    max_cost: number | null;
    max_running: number | null;
    max_daily_cost?: number | null;
    retry_delay_secs?: number;
    prune_days?: number | null;
    resume_interrupted?: boolean;
    /** Validade do cache de estado do GitHub, em segundos. */
    github_status_secs?: number;
  };
  /** Editor de "Abrir no editor" (`AV_EDITOR`). */
  editor?: string;
  /** Gasto das tarefas criadas nas últimas 24 h. */
  spent_last_day?: number | null;
  /** Intervalo da indexação das sessões locais, em segundos; 0 = desligada. */
  session_scan_secs?: number;
  /** Intervalo do laço que relê as sessões mexidas há pouco, em segundos; 0 = desligado. */
  session_watch_secs?: number;
  /** Pastas do Claude Code lidas, uma por conta, a principal primeiro (`AV_CLAUDE_HOMES`). */
  claude_homes?: string[];
  /** Pasta onde o statusline do Claude Code deixa os limites de cada conta (`AV_LIMITS_DIR`). */
  limits_dir?: string | null;
  /** Linhas de log das CLIs lidas e as que nenhum parser reconheceu, desde a subida. */
  formats?: FormatStats[];
}

/** Um tipo de linha que nenhum parser reconheceu e quantas vezes apareceu. */
export interface UnknownType {
  name: string;
  count: number;
}

/** Formato lido de um agent numa origem (espelha `formats::FormatStats`). */
export interface FormatStats {
  agent: AgentKind;
  /** `stream`: saída ao vivo das tarefas; `session`: logs das sessões em disco. */
  source: "stream" | "session";
  lines: number;
  unknown_lines: number;
  /** Os tipos desconhecidos mais frequentes. */
  unknown_types: UnknownType[];
  last_unknown_at: string | null;
}

/** Saúde do daemon (`GET /health`). Os campos além de `ok`/`version` faltam em daemons antigos. */
export interface DaemonHealth {
  ok: boolean;
  version: string;
  uptime_secs?: number;
  tasks?: { running: number; queued: number; processes: number } | null;
  /** Clientes ouvindo o barramento (WebSockets, webhook, esperas). */
  subscribers?: number | null;
  /** Mensagens perdidas por ouvintes lentos desde a subida. */
  bus_lagged?: number | null;
  db_bytes?: number | null;
  /** Soma das linhas de log que nenhum parser reconheceu. */
  unknown_lines?: number | null;
  formats?: FormatStats[] | null;
  terminals?: number;
}

/** Estado real de `gh`/`az` (`GET /system/tools`). */
export interface ToolCheck {
  provider: IntegrationProvider;
  binary: string;
  /** `null`: não instalada. */
  path: string | null;
  version: string | null;
  /** Conta logada; sem ela e com `error`, o login falhou. */
  account: string | null;
  /** Extensão azure-devops do `az`. */
  extension: string | null;
  error: string | null;
}

export interface SystemTools {
  integrations: ToolCheck[];
  editor: { command: string; path: string | null };
}

export interface AgentInfo {
  kind: AgentKind;
  label: string;
  binary: string;
  path: string | null;
  available: boolean;
  /** Contas do Claude Code, a principal primeiro. */
  accounts?: AccountInfo[];
}

/** Espelha `AccountInfo`: uma conta do Claude Code para escolher ou mostrar. */
export interface AccountInfo {
  /** Nome da pasta de configuração sem o ponto (`claude-work`); é o que vai em `TaskSpec.account`. */
  name: string;
  /** Apelido dado nas Configurações. */
  label?: string | null;
}

/** Espelha `ClaudeFolder`: uma pasta de conta do Claude Code, como o usuário configurou. */
export interface ClaudeFolder {
  path: string;
  label?: string | null;
}

/** Espelha `ClaudeAccountsSetting` (`PUT /accounts/claude`). */
export interface ClaudeAccountsSetting {
  /** `true`: as pastas são as achadas sozinhas e `folders` só dá apelidos. */
  automatic: boolean;
  folders: ClaudeFolder[];
}

/** Espelha `ClaudeAccount` (`GET /accounts/claude`). */
export interface ClaudeAccount {
  name: string;
  path: string;
  label?: string | null;
  /** A conta do daemon: não sai da lista. */
  primary: boolean;
  /** Achada sozinha (`~/.claude-*` ou `AV_CLAUDE_HOMES`). */
  detected: boolean;
  /** A pasta tem `projects/`, onde o Claude Code guarda as conversas. */
  has_sessions: boolean;
  /** O statusline da conta repassa os limites do plano ao av (`installed`), tem outro (`other`) ou nenhum. */
  statusline: "none" | "other" | "installed";
  /** Última leitura de limites que o statusline gravou. */
  limits_at?: string | null;
}

export interface ClaudeAccounts {
  automatic: boolean;
  accounts: ClaudeAccount[];
}

export interface TerminalTarget {
  /** `null`: shell do usuário, só em pastas de projetos ou de tarefas. */
  agent: AgentKind | null;
  cwd: string;
  session_id: string | null;
}

export interface TerminalInfo extends TerminalTarget {
  id: string;
  exit_code: number | null;
}

/** Uso agregado por dia local, agent, modelo e pasta (`GET /stats/usage`). Espelha `UsageRow`. */
export interface UsageRow {
  day: string;
  agent: AgentKind;
  model: string | null;
  cwd: string;
  tasks: number;
  failed: number;
  cost_usd: number;
  duration_s: number;
  tokens_in?: number;
  tokens_out?: number;
  /** Plano por assinatura: quanto custaria pela API (não é gasto). */
  api_equivalent_usd?: number | null;
  /** Parte de `cost_usd` calculada pelo preço do modelo, e não informada pela CLI. */
  estimated_usd?: number;
  /** Origem da linha; sem o campo, é `task`. Nas sessões, `tasks` conta as sessões ativas no dia. */
  source?: "task" | "session";
}

/** Atividade por dia da semana (0 = domingo) e hora local (`GET /stats/hours`). Espelha `HourActivity`. */
export interface HourActivity {
  weekday: number;
  hour: number;
  count: number;
}

/** De onde vêm as linhas de uso (`?source=`). */
export type UsageSource = "tasks" | "sessions" | "all";

/** Estatísticas de uma sessão local já indexada (`GET /sessions/stats`). */
export interface SessionStats {
  agent: AgentKind;
  id: string;
  /** Do mais usado ao menos usado. */
  models: string[];
  tokens: { input: number; output: number; cached?: number; cache_write?: number };
  /** Gasto, estimado ou informado pela CLI. */
  cost_usd: number | null;
  /** Calculado pelos tokens. */
  cost_estimated: boolean;
  /** Plano por assinatura: quanto custaria pela API (não é gasto). */
  api_equivalent_usd: number | null;
  plan: string | null;
  messages: number;
  tool_calls: number;
  tool_errors: number;
  first_at: string | null;
  last_at: string | null;
}

/** Linha curta do que uma sessão ativa disse ou fez por último. */
export interface ActiveLine {
  kind: "user" | "agent" | "tool" | "error";
  text: string;
  at: string | null;
}

/** Sessão local cujo arquivo mudou há pouco (`GET /sessions/active`). Os opcionais faltam em daemon antigo. */
export interface ActiveSession {
  agent: AgentKind;
  id: string;
  cwd: string | null;
  title: string | null;
  last_event_at: string;
  model?: string | null;
  started_at?: string | null;
  /** Da mais antiga à mais nova. */
  recent?: ActiveLine[];
  /** Tarefa do av dona da sessão (também nas sessões filhas dela). */
  task_id?: string | null;
}

/** Sessão local de uma CLI ou tarefa do av (`NodeRef` em `comms/mod.rs`). */
export type NodeRef =
  | { kind: "session"; agent: AgentKind; id: string }
  | { kind: "task"; id: string };

/** O que se sabe do texto: `encrypted` é o Codex, que grava cifrado o que o pai manda ao filho. */
export type CommsContent = "text" | "encrypted" | "missing";
/** `exact` pela chave nativa ou pelo banco do av; `inferred` por texto e horário; `unresolved` só uma ponta. */
export type CommsConfidence = "exact" | "inferred" | "unresolved";
export type LinkKind = "subagent" | "delegate" | "worker";
export type MessageStatus = "failed" | "sent" | "delivered" | "read";

/** Ligação pai → filho (`AgentLink`); `child` nulo quando o filho ainda não foi indexado. */
export interface AgentLink {
  parent: NodeRef;
  child: NodeRef | null;
  kind: LinkKind;
  confidence: CommsConfidence;
  label: string | null;
  agent_type: string | null;
  prompt: string | null;
  prompt_state: CommsContent;
  created_at: string | null;
}

/** Mensagem entre agents (`AgentMessage`); `handback` é o relatório final de um subagente ao pai. */
export interface AgentMessage {
  id: string;
  from: NodeRef | null;
  from_name: string | null;
  to: NodeRef | null;
  to_name: string | null;
  body: string | null;
  content: CommsContent;
  status: MessageStatus;
  confidence: CommsConfidence;
  handback: boolean;
  sent_at: string | null;
  delivered_at: string | null;
  read_at: string | null;
}

/** `GET /sessions/{agent}/{id}/comms` e `GET /tasks/{id}/comms`. */
export interface CommsView {
  node: NodeRef;
  parents: AgentLink[];
  children: AgentLink[];
  messages: AgentMessage[];
}

export interface CommsTreeNode {
  node: NodeRef;
  parent: NodeRef | null;
  label: string | null;
  depth: number;
}

/** `GET /comms/tree`: nós em largura a partir da raiz e as mensagens entre eles. */
export interface CommsTree {
  root: NodeRef;
  nodes: CommsTreeNode[];
  messages: AgentMessage[];
  truncated: boolean;
}

/** Webhook de fim de tarefa (configuração do daemon, `GET/POST /webhook`). */
export interface WebhookSettings {
  enabled: boolean;
  url: string;
  format: "json" | "text";
  completed: boolean;
  failed: boolean;
  cancelled: boolean;
  review: boolean;
  subtasks: boolean;
  /** Pastas de projetos; vazia avisa de todos. */
  projects?: string[];
  /** Etiquetas; vazia avisa de todas as tarefas. */
  labels?: string[];
}

/** Pacote portátil de presets e modelos (`GET /config/export`); o daemon valida na importação. */
export type ConfigBundle = { version: number; presets: unknown[]; templates: unknown[] };

/** Espelha `ImportReport`. */
export interface ImportReport {
  presets_created: number;
  presets_updated: number;
  templates_created: number;
  templates_updated: number;
  projects_updated?: number;
  label_rules_added?: number;
  favorites_added?: number;
  warnings: string[];
}

/** Commit da branch do projeto e a tarefa que o mesclou, se houver (`ProjectCommit`). */
export interface ProjectCommit extends GitCommit {
  task: Task | null;
}

/** Espelha `PresetUsage`: uso de um preset no período. */
export interface PresetUsage {
  preset_id: string;
  tasks: number;
  failed: number;
  cost_usd: number;
}

/** Espelha `LimitStatus`. */
export type LimitStatus = "allowed" | "warning" | "rejected";

/** Espelha `UsageLimit`: uma janela de limite do plano por assinatura. */
export interface UsageLimit {
  /** `five_hour`, `weekly` ou o nome que a CLI usar. */
  window: string;
  used_percent: number | null;
  resets_at: string | null;
  status: LimitStatus;
}

/** Espelha `AgentLimits`: últimos limites que um agent informou (`GET /limits`). */
export interface AgentLimits {
  agent: AgentKind;
  /** Conta do Claude Code (nome da pasta de configuração, como `claude-work`). */
  account?: string | null;
  limits: UsageLimit[];
  /** Plano da assinatura, quando a CLI informa (`plus`, `pro`). */
  plan?: string | null;
  updated_at: string;
}

/** Espelha `TaskActivity`: último evento de uma tarefa com a CLI aberta. */
export interface TaskActivity {
  id: string;
  last_event_at: string;
}

/** Espelha `FailureKind`. */
export type FailureKind = "rate_limit" | "auth" | "network" | "context" | "timeout";

/** Espelha `TaskPreview`: o que o agent receberia, sem criar a tarefa. */
export interface TaskPreview {
  instructions: string | null;
  role: string | null;
  cwd: string;
  program: string;
  args: string[];
  stdin: string;
  /** Etiquetas que as regras automáticas vão pôr na tarefa. */
  labels?: string[];
}

/** Espelha `ToolUsage`: chamadas de uma ferramenta por agent no período. */
export interface ToolUsage {
  agent: AgentKind;
  tool: string;
  calls: number;
  tasks: number;
}

/** Espelha `EstimateBasis`: critério que gerou a estimativa. */
export type EstimateBasis = "preset" | "model" | "agent";

/** Espelha `TaskEstimate`: custo e duração típicos das tarefas parecidas já terminadas. */
export interface TaskEstimate {
  basis: EstimateBasis;
  samples: number;
  cost_p50: number | null;
  cost_p90: number | null;
  duration_p50_s: number | null;
  duration_p90_s: number | null;
  success_rate: number | null;
}

/** Filtros da estimativa; vazios ficam de fora. */
export interface EstimateQuery {
  agent?: AgentKind | null;
  model?: string | null;
  preset_id?: string | null;
  project?: string | null;
}

/** Espelha `OpenWorktree` e `WorktreeReport`. */
export interface OpenWorktree {
  task: Task;
  size_bytes: number | null;
  size_partial: boolean;
}

export interface WorktreeReport {
  open: OpenWorktree[];
  orphans: string[];
}

/** Espelha `PruneReport`. */
export interface PruneReport {
  tasks: number;
  subtasks: number;
  skipped: number;
  dry_run: boolean;
}

/** Modelo de tarefa: um envio que se repete, rodado com um clique. Espelha `TemplateInput`. */
export interface TemplateInput {
  name: string;
  agent: AgentKind;
  prompt: string;
  project_id: string | null;
  preset_id: string | null;
  role: string | null;
  model: string | null;
  effort: string | null;
  autonomy: Autonomy;
  isolated: boolean;
}

/** Espelha `TaskTemplate` (os campos de `TemplateInput` vêm achatados). */
export interface TaskTemplate extends TemplateInput {
  id: string;
  created_at: string;
  updated_at: string;
}

/** Trecho de uma tarefa encontrada pela busca; o que casou fica entre `\u0002` e `\u0003`. */
export interface SearchHit {
  seq: number;
  kind: string;
  snippet: string;
}

export interface SearchResult {
  task: Task;
  hits: SearchHit[];
}

export const DAEMON_ADDR: string = import.meta.env.VITE_AV_ADDR ?? "127.0.0.1:7317";
const BASE = `http://${DAEMON_ADDR}/api`;

export class ApiError extends Error {
  constructor(message: string, readonly status: number) {
    super(message);
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(`${BASE}${path}`, {
    ...init,
    headers: init?.body ? { "Content-Type": "application/json" } : undefined,
  });
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    const raw = await resp.text().catch(() => "");
    let message: string | undefined;
    try {
      message = (JSON.parse(raw) as { error?: string }).error;
    } catch {
      message = raw.trim().slice(0, 300) || undefined;
    }
    throw new ApiError(message ?? i18next.t("error.daemonResponse", { status: resp.status }), resp.status);
  }
  const text = await resp.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

/** A conversa da tarefa em Markdown (`GET /tasks/{id}/export`). */
async function exportTask(id: string, tools: boolean): Promise<string> {
  const resp = await fetch(`${BASE}/tasks/${id}/export?tools=${tools}`);
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    const raw = await resp.text().catch(() => "");
    let message: string | undefined;
    try {
      message = (JSON.parse(raw) as { error?: string }).error;
    } catch {
      message = raw.trim().slice(0, 300) || undefined;
    }
    throw new ApiError(message ?? i18next.t("error.daemonResponse", { status: resp.status }), resp.status);
  }
  return resp.text();
}

/** O diff inteiro da worktree para `git apply` (`GET /tasks/{id}/patch`). */
async function taskPatch(id: string): Promise<string> {
  const resp = await fetch(`${BASE}/tasks/${id}/patch`);
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    const raw = await resp.text().catch(() => "");
    let message: string | undefined;
    try {
      message = (JSON.parse(raw) as { error?: string }).error;
    } catch {
      message = raw.trim().slice(0, 300) || undefined;
    }
    throw new ApiError(message ?? i18next.t("error.daemonResponse", { status: resp.status }), resp.status);
  }
  return resp.text();
}

/** As tarefas do filtro em CSV (`GET /tasks/export.csv`), com BOM para o Excel. */
async function exportTasksCsv(filter: TaskFilter, sep: "," | ";"): Promise<string> {
  const params = filterParams(filter, new URLSearchParams({ sep }));
  const resp = await fetch(`${BASE}/tasks/export.csv?${params}`);
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    const raw = await resp.text().catch(() => "");
    let message: string | undefined;
    try {
      message = (JSON.parse(raw) as { error?: string }).error;
    } catch {
      message = raw.trim().slice(0, 300) || undefined;
    }
    throw new ApiError(message ?? i18next.t("error.daemonResponse", { status: resp.status }), resp.status);
  }
  return resp.text();
}

export const api = {
  exportTask,
  taskPatch,
  exportTasksCsv,
  health: () => request<DaemonHealth>("/health"),
  systemTools: () => request<SystemTools>("/system/tools"),
  system: () => request<SystemInfo>("/system"),
  presets: () => request<Preset[]>("/presets"),
  activity: () => request<TaskActivity[]>("/tasks/activity"),
  limits: () => request<AgentLimits[]>("/limits"),
  presetUsage: (days: number) => request<PresetUsage[]>(`/stats/presets?days=${days}`),
  favoritePrompts: () => request<string[]>("/prompts/favorites"),
  setFavoritePrompts: (list: string[]) =>
    request<string[]>("/prompts/favorites", { method: "PUT", body: JSON.stringify(list) }),
  createPreset: (input: PresetInput) =>
    request<Preset>("/presets", { method: "POST", body: JSON.stringify(input) }),
  updatePreset: (id: string, input: PresetInput) =>
    request<Preset>(`/presets/${id}`, { method: "PUT", body: JSON.stringify(input) }),
  deletePreset: (id: string) => request<void>(`/presets/${id}`, { method: "DELETE" }),
  duplicatePreset: (id: string) => request<Preset>(`/presets/${id}/duplicate`, { method: "POST" }),
  agents: () => request<AgentInfo[]>("/agents"),
  models: (kind: AgentKind, signal?: AbortSignal) =>
    request<ModelInfo[]>(`/agents/${kind}/models`, { signal }),
  tasks: (limit = 200, before?: string, filter: TaskFilter = {}) => {
    const params = filterParams(filter, new URLSearchParams({ limit: String(limit) }));
    if (before) params.set("before", before);
    return request<Task[]>(`/tasks?${params}`);
  },
  task: (id: string) => request<Task>(`/tasks/${id}`),
  /** A tarefa raiz e todas as subtarefas delegadas a partir dela, da mais antiga à mais nova. */
  taskTree: (id: string) => request<Task[]>(`/tasks/${id}/tree`),
  taskCounts: (filter: TaskFilter = {}) => {
    const params = filterParams(filter).toString();
    return request<TaskCounts>(`/tasks/counts${params ? `?${params}` : ""}`);
  },
  /** Uso dos últimos `days` dias, agrupado no fuso do navegador. */
  usage: (days: number, source: UsageSource = "tasks") =>
    request<UsageRow[]>(
      `/stats/usage?days=${days}&tz_offset=${-new Date().getTimezoneOffset()}${source === "tasks" ? "" : `&source=${source}`}`,
    ),
  search: (q: string, limit = 50, signal?: AbortSignal) =>
    request<SearchResult[]>(`/search?${new URLSearchParams({ q, limit: String(limit) })}`, { signal }),
  templates: () => request<TaskTemplate[]>("/templates"),
  createTemplate: (input: TemplateInput) =>
    request<TaskTemplate>("/templates", { method: "POST", body: JSON.stringify(input) }),
  updateTemplate: (id: string, input: TemplateInput) =>
    request<TaskTemplate>(`/templates/${id}`, { method: "PUT", body: JSON.stringify(input) }),
  deleteTemplate: (id: string) => request<void>(`/templates/${id}`, { method: "DELETE" }),
  duplicateTemplate: (id: string) => request<TaskTemplate>(`/templates/${id}/duplicate`, { method: "POST" }),
  /** Roda o modelo no projeto dele ou em `projectId`. */
  runTemplate: (id: string, projectId?: string | null, vars: Record<string, string> = {}) =>
    request<Task>(`/templates/${id}/run`, { method: "POST", body: JSON.stringify({ project_id: projectId ?? null, vars }) }),
  /** Apaga (ou, com `dryRun`, conta) tarefas encerradas há mais de `days` dias. */
  prune: (days: number, includeReview: boolean, dryRun: boolean) =>
    request<PruneReport>("/tasks/prune", {
      method: "POST",
      body: JSON.stringify({ days, include_review: includeReview, dry_run: dryRun }),
    }),
  /** Continua uma sessão local da CLI como tarefa (ou chat do painel, com `chat`) do daemon, na pasta da sessão. */
  continueSession: (agent: AgentKind, sessionId: string, body: { prompt: string; autonomy: Autonomy; chat?: boolean }) =>
    request<Task>(`/sessions/${agent}/${encodeURIComponent(sessionId)}/continue`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  /** Primeira linha de `<cli> --version`; `refresh` ignora o cache de 10 min do daemon. */
  agentVersion: (kind: AgentKind, refresh = false) =>
    request<{ version: string }>(`/agents/${kind}/version${refresh ? "?refresh=true" : ""}`),
  /** Fixa/desafixa, anota e etiqueta a tarefa (`labels` substitui a lista inteira). */
  annotateTask: (id: string, body: AnnotateBody) =>
    request<Task>(`/tasks/${id}/annotate`, { method: "POST", body: JSON.stringify(body) }),
  /** Etiquetas em uso, das mais usadas às menos usadas. */
  labels: () => request<LabelCount[]>("/labels"),
  /** Worktrees abertas (com tamanho) e pastas órfãs na pasta de worktrees do daemon. */
  worktrees: () => request<WorktreeReport>("/worktrees"),
  webhook: () => request<WebhookSettings>("/webhook"),
  saveWebhook: (settings: WebhookSettings) =>
    request<WebhookSettings>("/webhook", { method: "POST", body: JSON.stringify(settings) }),
  /** Manda um aviso de exemplo com a configuração da tela, sem salvar. */
  testWebhook: (settings: WebhookSettings) =>
    request<{ ok: boolean }>("/webhook/test", { method: "POST", body: JSON.stringify(settings) }),
  /** Comenta na issue/work item de onde a tarefa saiu. */
  commentOnSource: (id: string, body: string) =>
    request<{ ok: boolean; url: string }>(`/tasks/${id}/source/comment`, { method: "POST", body: JSON.stringify({ body }) }),
  exportConfig: () => request<ConfigBundle>("/config/export"),
  importConfig: (bundle: unknown) =>
    request<ImportReport>("/config/import", { method: "POST", body: JSON.stringify(bundle) }),
  /** Abre a pasta da tarefa (a worktree, se houver) ou do projeto no editor do daemon (`AV_EDITOR`). */
  openTaskInEditor: (id: string) => request<{ opened: string }>(`/tasks/${id}/open-editor`, { method: "POST" }),
  openProjectInEditor: (id: string) => request<{ opened: string }>(`/projects/${id}/open-editor`, { method: "POST" }),
  /** Cancela as tarefas ativas do usuário (com subtarefas), de um projeto ou de todos. */
  cancelAll: (project?: string | null) =>
    request<{ cancelled: number }>("/tasks/cancel-all", { method: "POST", body: JSON.stringify({ project: project ?? null }) }),
  /** Nas sessões, `tasks` de cada linha conta sessões. */
  toolUsage: (days: number, source: UsageSource = "tasks") =>
    request<ToolUsage[]>(`/stats/tools?days=${days}${source === "tasks" ? "" : `&source=${source}`}`),
  hourActivity: (days: number, source: UsageSource = "tasks") =>
    request<HourActivity[]>(`/stats/hours?days=${days}&tz_offset=${-new Date().getTimezoneOffset()}&source=${source}`),
  /** As tarefas mais caras do período (gasto ou equivalente em API). */
  costliestTasks: (days: number, limit = 5) =>
    request<Task[]>(`/stats/top-tasks?days=${days}&limit=${limit}&tz_offset=${-new Date().getTimezoneOffset()}`),
  estimate: (query: EstimateQuery) => {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(query)) if (value) params.set(key, value);
    return request<TaskEstimate>(`/stats/estimate?${params}`);
  },
  deleteTask: (id: string) => request<void>(`/tasks/${id}`, { method: "DELETE" }),
  projects: () => request<Project[]>("/projects"),
  addProject: (path: string) =>
    request<Project>("/projects", { method: "POST", body: JSON.stringify({ path }) }),
  updateProject: (id: string, body: { name?: string; instructions?: string; defaults?: ProjectDefaults }) =>
    request<Project>(`/projects/${id}`, { method: "PUT", body: JSON.stringify(body) }),
  pauseProject: (id: string, paused: boolean) =>
    request<Project>(`/projects/${id}/pause`, { method: "POST", body: JSON.stringify({ paused }) }),
  removeProject: (id: string) => request<void>(`/projects/${id}`, { method: "DELETE" }),
  projectGit: (id: string) => request<GitInfo | null>(`/projects/${id}/git`),
  githubStatus: (refresh?: boolean) =>
    request<ProjectRepoStatus[]>(`/github/status${refresh ? "?refresh=true" : ""}`),
  projectIntegrations: (id: string) => request<IntegrationInfo[]>(`/projects/${id}/integrations`),
  workItems: (projectId: string, provider: IntegrationProvider, q: string, signal?: AbortSignal) =>
    request<WorkItem[]>(`/projects/${projectId}/work-items?${new URLSearchParams({ provider, q })}`, { signal }),
  workItem: (projectId: string, provider: IntegrationProvider, id: string) =>
    request<WorkItem>(`/projects/${projectId}/work-items/${encodeURIComponent(id)}?provider=${provider}`),
  integrationSettings: () => request<{ settings: IntegrationSettings; clis: CliStatus[] }>("/integrations"),
  saveIntegrationSettings: (settings: IntegrationSettings) =>
    request<IntegrationSettings>("/integrations", { method: "POST", body: JSON.stringify(settings) }),
  testIntegration: (provider: IntegrationProvider, settings: IntegrationSettings) =>
    request<ConnectionTest>("/integrations/test", { method: "POST", body: JSON.stringify({ provider, settings }) }),
  events: (id: string, after?: number) =>
    request<TaskEvent[]>(`/tasks/${id}/events${after != null ? `?after=${after}` : ""}`),
  /** Os últimos `n` eventos, em ordem. */
  recentEvents: (id: string, n: number) => request<TaskEvent[]>(`/tasks/${id}/events?tail=${n}`),
  previewTask: (spec: TaskSpec) => request<TaskPreview>("/tasks/preview", { method: "POST", body: JSON.stringify(spec) }),
  submit: (spec: TaskSpec) =>
    request<Task>("/tasks", { method: "POST", body: JSON.stringify(spec) }),
  cancel: (id: string) => request<void>(`/tasks/${id}/cancel`, { method: "POST" }),
  /** Tira a tarefa do painel de chats e a põe no quadro e nas listas. */
  promoteChat: (id: string) => request<Task>(`/tasks/${id}/promote`, { method: "POST" }),
  startNow: (id: string) => request<void>(`/tasks/${id}/start-now`, { method: "POST" }),
  retry: (id: string) => request<Task>(`/tasks/${id}/retry`, { method: "POST" }),
  sendMessage: (id: string, text: string) =>
    request<Task>(`/tasks/${id}/messages`, { method: "POST", body: JSON.stringify({ text }) }),
  wsUrl: () => `ws://${DAEMON_ADDR}/api/ws`,
  taskReview: (id: string) => request<TaskReview>(`/tasks/${id}/review`),
  taskFiles: (id: string, path: string) =>
    request<TaskFileListing>(`/tasks/${id}/files?path=${encodeURIComponent(path)}`),
  taskFile: (id: string, path: string) =>
    request<TaskFile>(`/tasks/${id}/file?path=${encodeURIComponent(path)}`),
  saveTaskFile: (id: string, path: string, file: TaskFile) =>
    request<TaskFile>(`/tasks/${id}/file?path=${encodeURIComponent(path)}`, {
      method: "PUT",
      body: JSON.stringify(file),
    }),
  /** O que mudou na pasta do projeto desde o HEAD; `null` fora de um repositório git. */
  projectChanges: (id: string) => request<TaskReview | null>(`/projects/${id}/changes`),
  /** Conteúdo do arquivo no HEAD do projeto (`null` se não existia), para o diff do editor. */
  projectFileBase: (id: string, path: string) =>
    request<string | null>(`/projects/${id}/base?path=${encodeURIComponent(path)}`),
  /** Conteúdo do arquivo no commit de onde a worktree da tarefa partiu. */
  taskFileBase: (id: string, path: string) =>
    request<string | null>(`/tasks/${id}/base?path=${encodeURIComponent(path)}`),
  /** Arquivos do projeto (relativos à pasta) para referenciar no prompt com `@`. */
  /** `null` fora de um repositório git. */
  projectCommits: (id: string, limit = 30) => request<ProjectCommit[] | null>(`/projects/${id}/commits?limit=${limit}`),
  projectFileIndex: (id: string) => request<{ files: string[]; truncated: boolean }>(`/projects/${id}/file-index`),
  projectFiles: (id: string, path: string) =>
    request<TaskFileListing>(`/projects/${id}/files?path=${encodeURIComponent(path)}`),
  projectFile: (id: string, path: string) =>
    request<TaskFile>(`/projects/${id}/file?path=${encodeURIComponent(path)}`),
  saveProjectFile: (id: string, path: string, file: TaskFile) =>
    request<TaskFile>(`/projects/${id}/file?path=${encodeURIComponent(path)}`, {
      method: "PUT",
      body: JSON.stringify(file),
    }),
  /** Sessões locais das CLIs dentro dos projetos cadastrados. */
  sessions: () => request<SessionList>("/sessions"),
  sessionStats: () => request<SessionStats[]>("/sessions/stats"),
  /** 404 quando a sessão ainda não foi indexada. */
  sessionStat: (agent: AgentKind, id: string) =>
    request<SessionStats>(`/sessions/${agent}/${encodeURIComponent(id)}/stats`),
  activeSessions: (minutes = 5) => request<ActiveSession[]>(`/sessions/active?minutes=${minutes}`),
  scanSessions: () => request<{ files: number; updated: number }>("/sessions/scan", { method: "POST" }),
  sessionComms: (agent: AgentKind, id: string) =>
    request<CommsView>(`/sessions/${agent}/${encodeURIComponent(id)}/comms`),
  taskComms: (id: string) => request<CommsView>(`/tasks/${id}/comms`),
  commsTree: (node: NodeRef) =>
    request<CommsTree>(`/comms/tree?${new URLSearchParams(node.kind === "task" ? { task: node.id } : { agent: node.agent, id: node.id })}`),
  /** Mensagens que saíram e não chegaram (ou falharam) nos últimos `days` dias. */
  commsPending: (days = 7) => request<AgentMessage[]>(`/comms/pending?days=${days}`),
  sessionConversation: (agent: AgentKind, id: string) =>
    request<ConversationEvent[]>(`/sessions/${agent}/${encodeURIComponent(id)}`),
  /** Sessão indexada, inclusive as filhas (subagentes, teammates, workers), que a lista não mostra. */
  sessionInfo: (agent: AgentKind, id: string) =>
    request<LocalSession & { parent: string | null }>(`/sessions/${agent}/${encodeURIComponent(id)}/info`),
  /** Busca de texto nas sessões locais (títulos e mensagens), mais recentes primeiro. */
  searchSessions: (q: string, limit = 30, signal?: AbortSignal) =>
    request<SessionSearchHit[]>(`/sessions/search?${new URLSearchParams({ q, limit: String(limit) })}`, { signal }),
  mergeWorktree: (id: string) => request<Task>(`/tasks/${id}/worktree/merge`, { method: "POST" }),
  discardWorktree: (id: string) => request<Task>(`/tasks/${id}/worktree/discard`, { method: "POST" }),
  terminals: () => request<TerminalInfo[]>("/terminals"),
  openTerminal: (target: TerminalTarget & { cols: number; rows: number }) =>
    request<TerminalInfo>("/terminals", { method: "POST", body: JSON.stringify(target) }),
  closeTerminal: (id: string) => request<void>(`/terminals/${id}/close`, { method: "POST" }),
  terminalWsUrl: (id: string) => `ws://${DAEMON_ADDR}/api/terminals/${id}/ws`,
  claudeAccounts: () => request<ClaudeAccounts>("/accounts/claude"),
  /** Troca as pastas das contas do Claude Code; o daemon valida e devolve as contas em uso. */
  setClaudeAccounts: (setting: ClaudeAccountsSetting) =>
    request<ClaudeAccounts>("/accounts/claude", { method: "PUT", body: JSON.stringify(setting) }),
  /** Põe (`on`) ou tira o repasse dos limites do plano no statusline da conta. */
  setClaudeStatusline: (account: string, on: boolean) =>
    request<ClaudeAccounts>(`/accounts/claude/${encodeURIComponent(account)}/statusline`, { method: on ? "POST" : "DELETE" }),
  labelRules: () => request<LabelRule[]>("/label-rules"),
  /** Troca a lista inteira de regras; o daemon valida, normaliza e devolve. */
  setLabelRules: (rules: LabelRule[]) =>
    request<LabelRule[]>("/label-rules", { method: "PUT", body: JSON.stringify(rules) }),
};

export const AGENT_LABEL: Record<AgentKind, string> = {
  claude_code: "Claude Code",
  codex: "Codex",
  omp: "Oh My Pi",
};

/** Nome curto para espaços estreitos (filtro de sessões da barra lateral). */
export const AGENT_SHORT_LABEL: Record<AgentKind, string> = {
  claude_code: "Claude",
  codex: "Codex",
  omp: "OMP",
};

export function isAgentKind(value: unknown): value is AgentKind {
  return typeof value === "string" && Object.hasOwn(AGENT_LABEL, value);
}

export const isTerminal = (s: TaskStatus) =>
  s === "completed" || s === "failed" || s === "cancelled";

/** Regra de etiqueta automática (`LabelRule` no core): a tarefa enviada pelo usuário ganha
 * `label` quando todas as condições presentes casam. `project` é a pasta de um projeto. */
export interface LabelRule {
  label: string;
  prompt_contains?: string | null;
  project?: string | null;
  agent?: AgentKind | null;
}
