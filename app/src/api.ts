import i18next from "i18next";
import { earlyToken, takeEarlyResponse } from "@/lib/early";
import { tauri } from "@/lib/tauri";

// Tipos gerados dos tipos Rust do core pelo ts-rs (`app/src/bindings/core.ts`). Depois de mudar um deles,
// rode `cargo bindings`; o CI confere se o arquivo gerado está em dia.
import type {
  MachineCatalog,
  ProjectGrant,
  RemoteAction,
  RemoteReview,
  RemoteSpec,
  RemoteTask,
  Attachment,
  Delivery,
  DeliveryReason,
  DeliveryItem,
  DeliveryNote,
  Watch,
  WatchItem,
  WatchOutcome,
  QueuedMessage,
  TaskPartial,
  BusMessage as CoreBusMessage,
  ContextBreak,
  ContextGroup,
  ContextHistory,
  ContextPart,
  ContextTask,
  ContextTurn,
  UsageHistory,
  UsagePurged,
  UsageRecalculated,
  PlannedWorkFields as CorePlannedWorkFields,
  PlannedWorkItem,
  PlannedWorkKind,
  PlannedWorkLink,
  PlannedWorkOverview,
  PlannedWorkStatus,
  PlannedWorkAction,
  PlannedWorkPolicy,
  PlannedWorkExternalLink as CorePlannedWorkExternalLink,
  PlannedWorkSyncDirection as CorePlannedWorkSyncDirection,
  AccountInfo,
  AwakeSettings,
  AwakeStatus,
  AgentHelpers,
  SuggestionAction,
  TaskSuggestion,
  TurnNote,
  WrapUp,
  ActiveLine,
  ActiveLineKind,
  ActiveSession,
  AgentInfo,
  AgentKind,
  AgentLimits,
  AgentLink,
  AgentMessage,
  Autonomy,
  BinarySource,
  CiState,
  ClaudeAccount,
  ClaudeAccounts,
  ClaudeAccountsSetting,
  ClaudeFolder,
  CliLink,
  Connection,
  ConnectionCandidate,
  ConnectionInput,
  Diagnostics,
  PluginLimit,
  PluginProblem,
  Problem,
  ProblemReport,
  ProblemSeverity,
  RemedyAction,
  PluginUsage,
  PluginUsageReport,
  ConnectionToolUsage,
  ConnectionTransport,
  Credential,
  CredentialSource,
  CredentialTarget,
  CandidateStatus,
  Skill,
  SkillCandidate,
  SkillFlags,
  SkillPlace,
  SkillSource,
  Upstream,
  CommsConfidence,
  CommsContent,
  CommsTree,
  CommsTreeNode,
  CommsView,
  Capability,
  ConnectionTest,
  ConversationEvent,
  ConversationKind,
  EstimateBasis,
  EventKind,
  FailureKind,
  FileChange,
  FileDiff,
  FormatSource,
  FormatStats,
  GitBranch,
  GitCommit,
  GitInfo,
  HourActivity,
  ImportReport,
  IntegrationInfo,
  IntegrationProvider,
  ResourceLimits,
  ResourceLimitsStatus,
  ReleaseList,
  ReleaseNotes,
  UpdateChannel,
  UpdateChannelInfo,
  UpdateStatus,
  SubtaskLimit,
  SubtaskLimits,
  LabelCount,
  AssistantAction,
  AssistantLevel,
  AssistantSettings,
  BlockedModels,
  LabelRule,
  LevelTarget,
  ModelLevel,
  ModelLevels,
  LimitStatus,
  LinkKind,
  LocalSession,
  McpServerRef,
  MessageStatus,
  ModelInfo,
  ModelPrice,
  ModelUsage,
  NodeRef,
  OpenWorktree,
  OrchestrationProfile,
  OrchestrationProfileInput,
  OrchestrationStage,
  PlanStageRun,
  ReviewForm,
  PlanStageStatus,
  StageFailure,
  StageGate,
  StageKind,
  Preset,
  PresetInput,
  PresetUsage,
  Project,
  ProjectCommit,
  ProjectDefaults,
  Workspace,
  WorkspaceChatInput,
  ProjectRepoStatus,
  PruneReport,
  RepoStatus,
  SearchHit,
  SearchResult,
  ProfileInfo,
  ServiceConfig,
  ServiceInput,
  ServicePrefs,
  ServicePrepare,
  ServiceSuggestion,
  StackFramePattern,
  SuggestionWarning,
  SessionList,
  SessionRef,
  SessionSearchHit,
  SessionStats,
  StatuslineState,
  Task,
  TaskSummary,
  TaskChange,
  TaskChangeKind,
  TaskChanges,
  TaskActivity,
  TaskCounts,
  TaskEstimate,
  TaskEvent,
  TaskPreview,
  TaskReview,
  TaskSpec,
  TaskStatus,
  ConversationLink,
  PullDraft,
  TaskPull,
  TaskWorktree,
  TriageFacts,
  TriageOpinion,
  TriageOutcome,
  TriagePick,
  TriageReason,
  TriageReport,
  TokenUsage,
  Provider,
  ToolCheck,
  ToolUsage,
  UnknownType,
  UsageLimit,
  UsageRow,
  UsageRowSource,
  WaitReason,
  WorkItem,
  WorkItemAttachment,
  WorkItemComment,
  WorkItemRef,
  WorkItemRelative,
  WorkItemState,
  WorktreeCheck,
  WorktreeFate,
  WorktreeReport,
  WorktreeState,
  WorktreeTriage,
} from "@/bindings/core";
import type { BenchmarkCache, ModelBenchmark } from "@/bindings/core";
import type { Collection, Featured, InstalledPackage, Localized, PackageContent, PackageInstall, PackageItem, PackagePage, PackagePlan, PackageRef, PageChange, PageCover, PageImage, PageShot, PlannedItem, StorePackage, StoreView } from "@/bindings/core";
export type { Collection, Featured, InstalledPackage, Localized, PackageContent, PackageInstall, PackageItem, PackagePage, PackagePlan, PackageRef, PageChange, PageCover, PageImage, PageShot, PlannedItem, StorePackage, StoreView };
export type { ContextBreak, ContextGroup, ContextHistory, ContextPart, ContextTask, ContextTurn };
export type { BenchmarkCache, ModelBenchmark, UsageRecalculated };
import type { ChatCommand, PluginContextItem, ReviewCheck } from "@/bindings/core";
export type { ChatCommand, PluginContextItem, ReviewCheck };
import type { BackgroundCommand, BackgroundTask, ChatKind, CliSubagent, CommandDetail, PlanItem, PlanStatus, StopReason, ToolImage } from "@/bindings/core";
export type { BackgroundCommand, BackgroundTask, ChatKind, CliSubagent, CommandDetail, PlanItem, PlanStatus, StopReason, ToolImage };
import type { PendingApproval, Preference, ProjectOrigin, PullReport } from "@/bindings/core";
import type { CodeDependent, CodeOverview, LibUse, ProjectCode } from "@/bindings/core";
export type { CodeDependent, CodeOverview, LibUse, ProjectCode };
import type { Feature, McpServer, McpState, RewindPreview } from "@/bindings/core";
export type { Feature, McpServer, McpState, RewindPreview };
export type { ItemColor, ItemIcon, ItemTexts } from "@/bindings/core";
export type { PendingApproval, Preference, ProjectOrigin, PullReport };
import type { Job, JobProgress, JobStatus, UsageAttempt } from "@/bindings/core";
import type { DeliveryGroup, PlannedWorkCheck } from "@/bindings/core";
export type { DeliveryGroup, PlannedWorkCheck };
import type { CancelledBy, SettingChange } from "@/bindings/core";
export type { CancelledBy, SettingChange };
import type { ServiceDraft } from "@/bindings/core";
export type { ServiceDraft };
import type { PermissionBy, PermissionSuggestion, RuleBehavior, SuggestedMode, ToolRule } from "@/bindings/core";
export type { PermissionBy, PermissionSuggestion, RuleBehavior, SuggestedMode, ToolRule };
import type { CacheTtl, WarmOutcome } from "@/bindings/core";
import type { CodeModeSetting, CompactionLimit, CompactionSetting, InheritedLimit } from "@/bindings/core";
export type { CodeModeSetting, CompactionLimit, CompactionSetting, InheritedLimit };
import type { BuildCleanup, BuildReport, CloseWhenMerged, HistoryReport, HistoryRetention, WorktreeIncludeSetting } from "@/bindings/core";
export type { BuildCleanup, BuildReport, CloseWhenMerged, HistoryReport, HistoryRetention, WorktreeIncludeSetting };
export type { CacheTtl, WarmOutcome };
import type { AppSettings, AppWallpaper, AppWallpaperSaved } from "@/bindings/core";
export type { AppSettings, AppWallpaper, AppWallpaperSaved };
import type { ChoiceSource, RunChoice, RunDefaults, SavedRunDefaults } from "@/bindings/core";
export type { ChoiceSource, RunChoice, RunDefaults, SavedRunDefaults };
import type { AccountLogin, AgentLogin, LoginMethod, LoginState, SessionFolder } from "@/bindings/core";
export type { AccountLogin, AgentLogin, LoginMethod, LoginState, SessionFolder };
import type {
  WorkflowAsk,
  WorkflowCall,
  WorkflowCause,
  WorkflowDiagnostic,
  WorkflowInfo,
  WorkflowInput,
  WorkflowInputKind,
  WorkflowNotice,
  WorkflowPermission,
  WorkflowProgress,
  WorkflowRun,
  WorkflowRunDetail,
  WorkflowRunItem,
  WorkflowRunOrigin,
  WorkflowRunStatus,
  WorkflowStepRun,
  WorkflowStepStatus,
  WorkflowStepUsage,
  WorkflowTemplate,
} from "@/bindings/core";
export type {
  WorkflowAsk,
  WorkflowCall,
  WorkflowCause,
  WorkflowDiagnostic,
  WorkflowInfo,
  WorkflowInput,
  WorkflowInputKind,
  WorkflowNotice,
  WorkflowPermission,
  WorkflowProgress,
  WorkflowRun,
  WorkflowRunDetail,
  WorkflowRunItem,
  WorkflowRunOrigin,
  WorkflowRunStatus,
  WorkflowStepRun,
  WorkflowStepStatus,
  WorkflowStepUsage,
  WorkflowTemplate,
};
import type { WorkItemChange, WorkItemChangeKind, WorkItemMention, WorkWatchBoard, WorkWatchStatus } from "@/bindings/core";
export type { WorkItemChange, WorkItemChangeKind, WorkItemMention, WorkWatchBoard, WorkWatchStatus };
import type {
  BotEvent,
  BotEventKind,
  LinkEdit,
  PublishedState,
  PullRef,
} from "@/bindings/core";
export type {
  BotEvent,
  BotEventKind,
  LinkEdit,
  PublishedState,
  PullRef,
};
// Bots genéricos, vínculos e agendamentos (ADR 0034).
import type {
  Avatar,
  Bot,
  BotInput,
  BotLink,
  BotLinkInput,
  BotRef,
  BotRunInput,
  BotSummary,
  BotTrigger,
  BotTriggerInput,
  PluginTrigger,
  LinkSummary,
  RecentRun,
  AgendaEntry,
  Recurrence,
  RunSource,
  Schedule,
  ScheduleInput,
  ScheduleTarget,
  TriggerAction,
  TriggerEvent,
} from "@/bindings/core";
export type {
  Avatar,
  Bot,
  BotInput,
  BotLink,
  BotLinkInput,
  BotRef,
  BotRunInput,
  BotSummary,
  BotTrigger,
  BotTriggerInput,
  PluginTrigger,
  LinkSummary,
  RecentRun,
  AgendaEntry,
  Recurrence,
  RunSource,
  Schedule,
  ScheduleInput,
  ScheduleTarget,
  TriggerAction,
  TriggerEvent,
};
export type { Job, JobProgress, JobStatus, UsageAttempt };
export type { Catalog, CatalogAgent, MachineCatalog, PendingAction, ProjectGrant, RemoteAction, RemoteDelivery, RemotePermission, RemoteReview, RemoteSpec, RemoteTask, SharedProject, StepRemote, StepRemotePhase } from "@/bindings/core";

export type {
  AccountInfo,
  AwakeSettings,
  AwakeStatus,
  AgentHelpers,
  SuggestionAction,
  TaskSuggestion,
  TurnNote,
  WrapUp,
  Attachment,
  Delivery,
  DeliveryReason,
  DeliveryItem,
  DeliveryNote,
  Watch,
  WatchItem,
  WatchOutcome,
  QueuedMessage,
  TaskPartial,
  ActiveLine,
  ActiveLineKind,
  ActiveSession,
  AgentInfo,
  AgentKind,
  AgentLimits,
  AgentLink,
  AgentMessage,
  Autonomy,
  BinarySource,
  CiState,
  ClaudeAccount,
  ClaudeAccounts,
  ClaudeAccountsSetting,
  ClaudeFolder,
  CliLink,
  Connection,
  ConnectionCandidate,
  ConnectionInput,
  Diagnostics,
  PluginLimit,
  PluginProblem,
  Problem,
  ProblemReport,
  ProblemSeverity,
  RemedyAction,
  PluginUsage,
  PluginUsageReport,
  ConnectionToolUsage,
  ConnectionTransport,
  Credential,
  CredentialSource,
  CredentialTarget,
  CandidateStatus,
  Skill,
  SkillCandidate,
  SkillFlags,
  SkillPlace,
  SkillSource,
  Upstream,
  CommsConfidence,
  CommsContent,
  CommsTree,
  CommsTreeNode,
  CommsView,
  Capability,
  ConnectionTest,
  ConversationEvent,
  ConversationKind,
  EstimateBasis,
  EventKind,
  FailureKind,
  FileChange,
  FileDiff,
  FormatSource,
  FormatStats,
  GitBranch,
  GitCommit,
  GitInfo,
  HourActivity,
  ImportReport,
  IntegrationInfo,
  IntegrationProvider,
  ResourceLimits,
  ResourceLimitsStatus,
  ReleaseList,
  ReleaseNotes,
  UpdateChannel,
  UpdateChannelInfo,
  UpdateStatus,
  SubtaskLimit,
  SubtaskLimits,
  LabelCount,
  AssistantAction,
  AssistantLevel,
  AssistantSettings,
  BlockedModels,
  LabelRule,
  LevelTarget,
  ModelLevel,
  ModelLevels,
  LimitStatus,
  LinkKind,
  LocalSession,
  McpServerRef,
  MessageStatus,
  ModelInfo,
  ModelPrice,
  ModelUsage,
  NodeRef,
  OpenWorktree,
  OrchestrationProfile,
  OrchestrationProfileInput,
  OrchestrationStage,
  PlanStageRun,
  PlanStageStatus,
  StageFailure,
  StageGate,
  StageKind,
  Preset,
  PresetInput,
  PresetUsage,
  Project,
  ProjectCommit,
  ProjectDefaults,
  Workspace,
  WorkspaceChatInput,
  ProjectRepoStatus,
  PruneReport,
  RepoStatus,
  SearchHit,
  SearchResult,
  ProfileInfo,
  ServiceConfig,
  ServiceInput,
  ServicePrefs,
  ServicePrepare,
  ServiceSuggestion,
  StackFramePattern,
  SuggestionWarning,
  SessionList,
  SessionRef,
  SessionSearchHit,
  SessionStats,
  StatuslineState,
  Task,
  TaskSummary,
  TaskChange,
  TaskChangeKind,
  TaskChanges,
  TaskActivity,
  TaskCounts,
  TaskEstimate,
  TaskEvent,
  TaskPreview,
  TaskReview,
  TaskSpec,
  TaskStatus,
  ConversationLink,
  PullDraft,
  TaskPull,
  TaskWorktree,
  TriageFacts,
  TriageOpinion,
  TriageOutcome,
  TriagePick,
  TriageReason,
  TriageReport,
  TokenUsage,
  Provider,
  ToolCheck,
  ToolUsage,
  UnknownType,
  UsageLimit,
  UsageRow,
  UsageRowSource,
  WaitReason,
  WorkItem,
  WorkItemAttachment,
  WorkItemComment,
  WorkItemRef,
  WorkItemRelative,
  WorkItemState,
  WorktreeCheck,
  WorktreeFate,
  WorktreeReport,
  WorktreeState,
  WorktreeTriage,
};

/**
 * O que `POST /tasks` e `POST /tasks/preview` aceitam. Os campos com `#[serde(default)]` no Rust podem
 * faltar no envio, e o daemon preenche o padrão; o `TaskSpec` gerado descreve a resposta, que traz todos.
 */
export type TaskSpecInput = Pick<TaskSpec, "agent" | "prompt" | "cwd"> & Partial<TaskSpec>;
/** `meta`: mapa inicial de `Task.meta`, fora do `TaskSpec` (chaves `namespace.nome`). */
export type TaskSubmission = TaskSpecInput & { attachments?: string[]; work_id?: string; meta?: Record<string, string> };

export type { PlannedWorkItem, PlannedWorkOverview, PlannedWorkLink, PlannedWorkKind, PlannedWorkStatus, PlannedWorkAction, PlannedWorkPolicy };
export interface PlannedWorkChildInput {
  kind: "feature" | "task";
  title: string;
  description?: string;
  criteria?: string[];
  children?: PlannedWorkChildInput[];
}

export type PlannedWorkFields = Pick<CorePlannedWorkFields, "title"> & Partial<CorePlannedWorkFields> & {
  children?: PlannedWorkChildInput[];
};
export type PlannedWorkSyncDirection = Exclude<CorePlannedWorkSyncDirection, "both">;
export type PlannedWorkExternalLink = Omit<CorePlannedWorkExternalLink, "local_status" | "url"> & { url: string | null };

export interface TaskFileListing {
  entries: { name: string; directory: boolean }[];
  truncated: boolean;
}

export interface TaskFile {
  text: string;
  /** Identifica esta versão do arquivo; volta ao gravar, para não passar por cima da mudança de outro programa. */
  revision: string;
  /** Grande demais para gravar: abre só para ler. */
  large?: boolean;
}

/** Sem `revision`, o arquivo é criado e não pode existir. */
export type TaskFileSave = Pick<TaskFile, "text"> & Partial<Pick<TaskFile, "revision">>;

/** O que `POST /tasks/{id}/annotate` aceita; campos ausentes não mudam. */
export interface AnnotateBody {
  pinned?: boolean;
  notes?: string;
  labels?: string[];
  /** Nome da tarefa; vazio volta a usar a primeira linha do pedido. */
  title?: string;
  /** O plano do agent que o usuário dispensou (`AgentPlan.id`); vazio volta a mostrá-lo. */
  dismissed_plan?: string;
}

/**
 * Resposta a um pedido de permissão (`POST /tasks/{id}/permissions/{request_id}`). `message` só ao negar (vai
 * ao agent); `suggestion`, só ao permitir: o índice em `suggestions` liberado junto, nesta sessão.
 */
export type PermissionAnswer =
  | { decision: "allow"; suggestion?: number; answers?: Record<string, string> }
  | { decision: "deny"; message?: string };

/** O que acompanha uma mensagem (`POST /tasks/{id}/messages`). */
export interface MessageOptions {
  /** Nomes devolvidos por `uploadAttachment`. */
  attachments?: string[];
  /** Nova autonomia, do turno em diante (só no envio imediato). */
  autonomy?: Autonomy;
  /** Novo modelo, do turno em diante; vazio volta ao padrão da CLI (só no envio imediato). */
  model?: string;
  /** Novo esforço, desta mensagem em diante; vazio volta ao padrão do modelo. Vale também na fila. */
  effort?: string;
  /** Com a tarefa rodando, a mensagem espera o turno acabar em vez de ser recusada. */
  queue?: boolean;
  /** O painel que a mensagem responde, com o que estava preenchido. */
  panel?: { id: string; values: unknown };
  /** Na fila, entra no turno em andamento assim que o agent puder ler (ADR 0073). */
  enter_turn?: boolean;
  /** Repete a mensagem que tem este `seq`: o daemon mantém quem a escreveu (ADR 0114). */
  resend?: number;
}

export type BusMessage =
  | CoreBusMessage
  /** O cliente perdeu mensagens; `seqs` traz o último evento gravado de cada tarefa ativa. */
  | { kind: "resync"; data?: { seqs: Record<string, number> } }
  /** Resposta ao `watch`: o último evento gravado das tarefas que o cliente passou a acompanhar. */
  | { kind: "watching"; data: { seqs: Record<string, number> } };

/** Uma máquina ligada a este computador (ADR 0129). */
export interface MachineInfo {
  id: string;
  generation: string;
  name: string;
  os: string;
  version: string;
  created_at: string;
  last_seen_at: string | null;
  connected: boolean;
  connected_since: string | null;
}

/** O central a que este computador se liga. `waiting` tenta de novo sozinho; `stopped` só volta com um convite novo. */
export interface CentralInfo {
  addr: string;
  id: string;
  name: string;
  fingerprint: string;
  joined_at: string;
  state: "connecting" | "connected" | "waiting" | "stopped" | "failed";
  since: string;
  reason: string | null;
  warning: string | null;
}

/** Os dois lados da ligação (`GET /machines`). `listener.configured` nulo: `AV_MACHINES_ADDR` está vazia. */
export interface MachinesOverview {
  name: string;
  listener: { configured: string | null; addr: string | null; fingerprint: string | null; error: string | null; warning: string | null };
  machines: MachineInfo[];
  central: CentralInfo | null;
}

/** `invite` é segredo e só vem na resposta de quem o pediu. */
export interface MachineInvite { invite: string; addr: string; fingerprint: string; expires_at: string }

/** O que este computador liberou para o central dele. */
export interface MachineGrants { central: { id: string; name: string } | null; grants: (ProjectGrant & { name: string })[] }

/** Recorte de `GET /tasks` e `GET /tasks/counts` (`status` só vale na lista). */
export interface TaskFilter {
  /** Id do projeto, ou `"none"` para as tarefas fora de todos os projetos. */
  project?: string;
  agent?: AgentKind;
  status?: TaskStatus;
  q?: string;
  /** ISO 8601: esconde as tarefas paradas que terminaram, e foram mescladas, antes. */
  since?: string;
  /** Só tarefas com esta etiqueta. */
  label?: string;
  /** Chats do painel: `true` só eles, `"all"` junto com as tarefas. Ausente: ficam de fora. */
  chat?: boolean | "all";
  /** Com `chat: true`, só os chats desta origem (`panel`: as conversas do usuário). */
  chat_kind?: ChatKind;
  /** `true`: só as tarefas principais (sem `parent_id`). Daemon antigo ignora e traz todas. */
  roots?: boolean;
  /** Só as que saíram destes itens; vale junto com `source_ids` (até 200). */
  source?: IntegrationProvider;
  source_ids?: string[];
  /** Endereço da fonte: só os itens que moram ali (organização ou repositório), em qualquer projeto. */
  source_home?: string;
  /** Também as tarefas que só citam o item como referência. */
  source_related?: boolean;
  /** Só as tarefas com estes pares de `meta` (`meta.<chave>=<valor>`); só a lista filtra por eles. */
  meta?: Record<string, string>;
}

function filterParams(filter: TaskFilter, params = new URLSearchParams()) {
  for (const [key, value] of Object.entries(filter)) {
    if (key === "meta") {
      for (const [name, wanted] of Object.entries((value ?? {}) as Record<string, string>)) params.set(`meta.${name}`, wanted);
    } else if (value !== undefined && value !== "") params.set(key, String(value));
  }
  return params;
}

/** Como o daemon está rodando (`GET /system`). */
/** Sintaxe do shell do daemon (`av_core::shell::ShellKind`). */
export type ShellKind = "posix" | "powershell" | "cmd";

/** Os arquivos de log do agent-vision: o app (com o daemon, se for o embutido), o daemon e o Chromium. */
export type LogName = "app" | "daemon" | "cef";
export type LogLevel = "trace" | "debug" | "info" | "warn" | "error";

export interface LogsQuery {
  file?: LogName;
  /** Deste nível para cima. */
  level?: LogLevel;
  q?: string;
  limit?: number;
}

export interface LogEntry {
  /** `null` nos do Chromium, que não grava o ano. */
  at: string | null;
  level: LogLevel;
  target: string;
  text: string;
  /** Quantos iguais e seguidos este representa. */
  count: number;
}

/** `GET /api/logs`: do mais velho para o mais novo. */
export interface LogsPage {
  dir: string;
  /** `null`: o do app e o do daemon, juntos pela hora. */
  file: LogName | null;
  files: { name: LogName; bytes: number; modified_at: string | null }[];
  entries: LogEntry[];
}

export interface SystemInfo {
  version: string;
  addr: string;
  pid: number;
  /** `av` quando sobe por `av daemon`; o binário do app quando foi ele que abriu. */
  executable: string | null;
  started_at: string;
  db_path: string;
  /** Uma cópia do banco antes de abri-lo em outra versão (`AV_DB_BACKUP`). */
  db_backup?: boolean;
  worktrees: string;
  /** Endpoint MCP de orquestração, sem o id da tarefa. */
  mcp_url: string | null;
  limits: {
    max_depth: number;
    max_active: number;
    work_retries?: number;
    work_corrections?: number;
    work_timeout_secs?: number | null;
    work_fallback_preset?: string | null;
    max_tree_tasks: number;
    /** Horas em que uma subtarefa criada conta em `max_tree_tasks` (`AV_TREE_TASKS_WINDOW_HOURS`); 0 conta todas. */
    tree_tasks_window_hours?: number;
    /** Esperas abertas por conversa (`AV_MAX_WATCHES`); 0 tira as ferramentas. */
    max_watches?: number;
    /** Turnos que os achados graves de uma subtarefa abrem em quem a delegou (`AV_MAX_FINDING_WAKES`); 0 não abre. */
    max_finding_wakes?: number;
    max_running: number | null;
    retry_delay_secs?: number;
    prune_days?: number | null;
    resume_interrupted?: boolean;
    /** Validade do cache do estado dos repositórios, em segundos (`AV_REPO_STATUS_SECS`). */
    repo_status_secs?: number;
    /** Processos vivos do Claude Code ao mesmo tempo (`AV_LIVE_SESSIONS`); 0 volta ao processo por turno. */
    live_sessions?: number;
    /** Segundos sem turno até o processo vivo fechar (`AV_LIVE_IDLE_SECS`). */
    live_idle_secs?: number;
    /** Prazo da espera pelos comandos em segundo plano, em segundos (`AV_LIVE_BACKGROUND_SECS`). */
    live_background_secs?: number;
    /** Execuções que um bot abre por hora a partir de eventos (`AV_BOT_RUNS_PER_HOUR`); 0 é sem teto. */
    bot_runs_per_hour?: number;
    /** Mudanças do assistente sem aprovação por hora, por conversa (`AV_ASSISTANT_ACTIONS_PER_HOUR`); 0 é sem teto. */
    assistant_actions_per_hour?: number;
    /** Quanto um pedido de permissão espera o usuário, em segundos (`AV_PERMISSION_TIMEOUT_SECS`). */
    permission_timeout_secs?: number;
  };
  /** Os limites de subtarefas que mudam pelo app: faixa, o que está salvo e o que o ambiente trava. */
  subtask_limits?: SubtaskLimits;
  /** As tarefas novas aprendem a montar painéis. */
  panels?: boolean;
  /** Editor de "Abrir no editor" (`AV_EDITOR`). */
  editor?: string;
  /** `env` quando veio de `AV_EDITOR`; `path`, o padrão do daemon. */
  editor_source?: BinarySource;
  /** Quais variáveis `AV_*` da aba Sistema estão definidas no ambiente do daemon (só os nomes). */
  env_set?: string[];
  /** O log do processo do daemon: o arquivo, o filtro (`AV_LOG`) e o teto em MB (`AV_LOG_MB`). */
  log_path?: string | null;
  log_filter?: string | null;
  log_max_mb?: number | null;
  /** Pasta do usuário do daemon; o "Copiar diagnóstico" a troca por `~`. */
  home?: string | null;
  /** Intervalo da indexação das sessões locais, em segundos; 0 = desligada. */
  session_scan_secs?: number;
  /** Intervalo do laço que relê as sessões mexidas há pouco, em segundos; 0 = desligado. */
  session_watch_secs?: number;
  /** Intervalo da vigia dos work items (`AV_WORK_WATCH_SECS`), em segundos; 0 = desligada. */
  work_watch_secs?: number;
  /** Intervalo da vigia de PRs dos bots (`AV_BOT_PR_WATCH_SECS`), em segundos; 0 = desligada. */
  bot_pr_watch_secs?: number;
  /** Intervalo da vigia dos pull requests das tarefas (`AV_TASK_PR_WATCH_SECS`); 0 é desligada. */
  task_pr_watch_secs?: number;
  /** Quantas vezes menos as vigias leem sem ninguém olhando o app (`AV_IDLE_WATCH_FACTOR`); 1 é o mesmo ritmo. */
  idle_watch_factor?: number;
  /** Relógio dos agendamentos (`AV_SCHEDULES`): desligado, nada roda sozinho na hora marcada. */
  schedules_enabled?: boolean;
  /** Benchmarks e preços de modelos (`AV_BENCHMARKS_TTL_HOURS`, cache local). */
  benchmarks?: {
    ttl_hours: number;
    /** A fonte em uso; nula: nenhum plugin ligado oferece. */
    provider: IntegrationProvider | null;
    key_configured: boolean;
    cached_models: number;
    fetched_at: string | null;
    stale: boolean;
  };
  /** Prazo entre o `SIGTERM` e o `SIGKILL` ao parar um serviço (`AV_SERVICE_STOP_SECS`). */
  service_stop_secs?: number;
  /** Shell dos terminais soltos e dos comandos dos serviços (`AV_SHELL`). */
  shell?: string;
  /** Sintaxe desse shell: o comando de um serviço é escrito nela. */
  shell_kind?: ShellKind;
  /** As suítes fixas que conferem as entregas: o nome e o comando por extenso. */
  check_suites?: { value: string; label: string }[];
  /** Intervalo entre consultas de saúde de um serviço com `health_url` (`AV_SERVICE_HEALTH_SECS`). */
  service_health_secs?: number;
  /** Teto de serviços de tarefas de pé (`AV_TASK_SERVICES_MAX`). */
  task_services_max?: number;
  /** Pastas extras onde as sugestões de serviço procuram JDKs (`AV_JDK_DIRS`). */
  jdk_dirs?: string[];
  /** Pastas do Claude Code lidas, uma por conta, a principal primeiro (`AV_CLAUDE_HOMES`). */
  claude_homes?: string[];
  /** Pasta onde o statusline do Claude Code deixa os limites de cada conta (`AV_LIMITS_DIR`). */
  limits_dir?: string | null;
  /** Pasta onde nascem os projetos clonados (`AV_PROJECTS`). */
  projects_dir?: string;
  /** Porta à parte em que outras máquinas ligam (`AV_MACHINES_ADDR`); nula: desligada. */
  machines_addr?: string | null;
  /** Teto da cópia das conversas de outras máquinas, em MB (`AV_REMOTE_CACHE_MB`); 0: sem limite. */
  remote_cache_mb?: number;
  /** O maior pacote de commits trocado com outra máquina, em MB (`AV_REMOTE_CODE_MB`); 0: sem limite. */
  remote_code_mb?: number;
  /** Servidores de onde tokens com escopo podem clonar (`AV_CLONE_HOSTS`). */
  clone_hosts?: string[];
  /** Pasta dos plugins (`AV_PLUGINS_DIR` ou `plugins` ao lado do banco). */
  plugins_dir?: string | null;
  /** Sandbox dos plugins: a ferramenta e a versão, ou por que está indisponível (plugins bloqueados). */
  windows_plugin_trust?: boolean;
  plugin_sandbox?: PluginSandbox;
  /** O bubblewrap pedido em `AV_BWRAP_BIN` (Linux); `null` usa o do PATH. */
  bwrap_bin?: string | null;
  /** Linhas de log das CLIs lidas e as que nenhum parser reconheceu, desde a subida. */
  formats?: FormatStats[];
  /** Validade da credencial de conexão vinda de comando, em segundos (`AV_CREDENTIAL_TTL_SECS`). */
  credential_ttl_secs?: number;
  /** Ociosidade até encerrar o processo de uma conexão stdio, em segundos (`AV_STDIO_IDLE_SECS`). */
  stdio_idle_secs?: number;
  /** Caracteres guardados de cada saída de ferramenta (`AV_TOOL_OUTPUT_CHARS`). */
  tool_output_chars?: number;
  /** O Claude Code recebe as ferramentas de plano, de onde sai o plano à vista (`AV_CLAUDE_PLAN_TOOLS`). */
  claude_plan_tools?: boolean;
  /** Os agents são orientados a manter o plano à vista em trabalho longo (`AV_AGENT_PLAN`). */
  agent_plan?: boolean;
  /** O daemon pede ao Codex o resumo do raciocínio (`AV_CODEX_REASONING_SUMMARY`). */
  codex_reasoning_summary?: boolean;
  /** O daemon pede ao Claude Code o resumo do raciocínio (`AV_CLAUDE_THINKING_SUMMARY`). */
  claude_thinking_summary?: boolean;
  /** As tarefas do usuário aprendem a deixar perguntas para ele (`AV_AGENT_QUESTIONS`). */
  agent_questions?: boolean;
  /** As subtarefas de uma mesma tarefa podem se avisar (`AV_SIBLING_NOTES`). */
  sibling_notes?: boolean;
  /** Os PRs e as issues entram sozinhos na conversa (`AV_CONVERSATION_LINKS`). */
  conversation_links?: boolean;
  /** Quantas vezes seguidas o daemon pede a correção de um painel (`AV_PANEL_FIXES`; 0: nunca). */
  panel_fixes?: number;
  /** Biblioteca de skills (`AV_SKILLS_DIR` ou `skills` ao lado do banco). */
  skills_dir?: string;
}

/** Estado e cache local dos benchmarks e preços de modelos (`GET /benchmarks`). */
export interface BenchmarkSnapshot {
  /** A fonte em uso; nula: nenhum plugin ligado oferece benchmarks. */
  provider: IntegrationProvider | null;
  /** As fontes ligadas, para escolher. */
  sources: IntegrationProvider[];
  /** A fonte usa uma chave que se cola aqui. */
  takes_key: boolean;
  key_configured: boolean;
  ttl_hours: number;
  stale: boolean;
  cache: BenchmarkCache | null;
}

/** Uma ferramenta como o botão Testar de uma conexão a viu. */
export interface TestedTool {
  name: string;
  description?: string;
  /** O servidor marca como leitura (`annotations.readOnlyHint`). */
  read_only_hint: boolean;
  /** Conta como leitura para a conexão (lista dela ou marcação do servidor). */
  read_only: boolean;
  /** Passa na lista de ferramentas da conexão. */
  offered: boolean;
}

/** `POST /connections/test`. */
export interface ConnectionTestResult {
  ok: boolean;
  error?: string;
  instructions?: string;
  tools: TestedTool[];
}

/** `GET /connections/usage`: uso por ferramenta e as conexões stdio com processo aberto. */
export interface ConnectionUsage {
  days: number;
  usage: ConnectionToolUsage[];
  running: string[];
}

/** Quem cita um nome do cofre (`kind` `connection`: a credencial da conexão `name`). */
export interface VaultUse {
  kind: string;
  name: string;
}

/** Um nome do cofre. O valor nunca vem do daemon. */
export interface VaultEntry {
  name: string;
  /** Quando o nome foi registrado; `null` para um nome só citado. */
  created_at: string | null;
  /** A última troca de valor; `null` se nunca foi trocado (ou é só citado). Opcional para daemons antigos. */
  changed_at?: string | null;

  defined: boolean;
  used_by: VaultUse[];
  state?: "defined" | "missing" | "locked" | "unavailable";
}

/** O que aconteceu com um nome do cofre: definido, trocado ou apagado. */
export type VaultAction = "created" | "changed" | "deleted";

/** Um registro do histórico de um nome do cofre (`GET /vault/{name}/history`): só a ação e a hora, nunca o valor. */
export interface VaultEvent {
  action: VaultAction;
  at: string;
}

/** `GET /vault`: os nomes registrados e os citados, e os citados que faltam. */
export interface VaultOverview {
  /** Sem chaveiro, definir pelo app não funciona: o valor vem da variável. */
  keyring: boolean;
  secrets: VaultEntry[];
  missing: string[];
}

/** `?account=` das rotas das CLIs: a conta do Claude Code, ou nada. */
function accountQuery(account?: string | null) {
  return account ? `?account=${encodeURIComponent(account)}` : "";
}

/** `GET /hub/clis`: o `av` que as CLIs abrem e o estado de cada uma (o Claude Code uma vez por conta). */
export interface CliLinks {
  av: string | null;
  clis: CliLink[];
}

/** `GET /tasks/{id}/tools`. */
export interface ToolsReport {
  /** `loaded`: entra no contexto já na abertura; `null` sem saber qual CLI recebe. */
  tools: { name: string; source: string; description?: string | null; bytes?: number; loaded?: boolean | null; ui_uri?: string | null }[];
  /** O peso de cada fonte em bytes, da maior para a menor. */
  sources?: { source: string; tools: number; bytes: number; loaded_bytes: number | null; instructions_bytes: number }[];
  skipped: { source: string; tool?: string; reason: string }[];
}

/** Estado de um plugin (`GET /plugins`). */
export type PluginStatus = "invalid" | "disabled" | "needs_approval" | "enabled";

/** Estado de execução de um plugin; `blocked` e `crashed` vêm com `runtime_reason`. */
export type PluginRuntime = "not_started" | "starting" | "running" | "blocked" | "crashed" | "stopped";

/** O sandbox dos plugins nesta máquina (`plugin_sandbox` de `GET /system`). */
export type PluginSandbox =
  | { available: true; tool: string; version: string }
  | { available: false; reason: string; kind?: SandboxUnavailable };

/** Por que o sandbox está indisponível: o sistema não tem sandbox, falta a ferramenta ou ela não funciona. */
export type SandboxUnavailable = "unsupported" | "missing" | "broken";

/** O que um plugin pede ou o que foi aprovado. `max_autonomy` só existe com `tasks:write`. */
export interface PluginPermissions {
  network: boolean;
  scopes: string[];
  max_autonomy: Autonomy | null;
}

/** Manifesto validado (`plugin.toml`). Conteúdo de terceiros: textos já limitados pelo daemon. */
/** Um evento que o plugin avisa e que pode disparar um bot. */
export interface PluginTriggerInfo {
  id: string;
  label: string;
  description?: string;
}

/** O rascunho de uma conexão MCP que o plugin sugere: o diálogo começa preenchido com ele. */
export interface SuggestedConnection extends Pick<ConnectionInput, "name" | "transport" | "credential"> {
  label: string;
}

export interface PluginManifest {
  id: string;
  name: string;
  version: string;
  api: number;
  description?: string;
  command: string[];
  contributes: { actions?: PluginAction[]; events: boolean; tools: boolean; settings?: string; work_items?: { label: string };
    triggers?: PluginTriggerInfo[]; connections?: SuggestedConnection[]; chat_commands?: { id: string; label: string; workflow?: string }[] };
  /** O provedor que o plugin é, e o que ele atende. */
  provides?: { provider: IntegrationProvider; label: string; capabilities: Capability[] };
  permissions: PluginPermissions;
  /** Os segredos que o usuário preenche, lidos só por este plugin. */
  secrets?: PluginSecret[];
  /** Os sites que o daemon chama por ele, com o segredo que vai em cada um. */
  http?: { host: string; secret?: string }[];
}

export interface PluginSecret {
  name: string;
  label: string;
  description?: string;
  /** Onde o usuário consegue o valor. */
  url?: string;
  required: boolean;
}

export interface PluginApproval extends PluginPermissions {
  command: string[];
  version: string;
  /** Resumo do conteúdo da pasta na aprovação (`sha256:...`); aprovações antigas não têm. */
  digest?: string;
}

/** Campo que muda e pede nova aprovação. */
export type PluginChange = "digest" | "command" | "network" | "scopes" | "max_autonomy";

export type PluginTone = "info" | "accent" | "danger" | "warning" | "success" | "muted";
export interface PluginChoice { id: string; label: string }
export interface PluginInput extends PluginChoice {
  required: boolean; kind?: "text" | "select" | "date" | "time" | "textarea" | "project" | "task"; options?: PluginChoice[]; value?: string;
}
export type PluginBlock =
  | { type: "progress"; label: string; value: number; max: number }
  | { type: "tabs"; id: string; label: string; value: string; options: (PluginChoice & { count?: number | null; tone?: PluginTone | null })[] }
  | { type: "search"; id: string; label: string; value: string }
  | { type: "compose"; id: string; prompt: string; delegate?: boolean }
  | { type: "delegate"; id: string; prompt: string; project?: string | null }
  | { type: "list"; id: string; group?: string | null; tone?: PluginTone | null; items: (PluginChoice & { task?: string | null; project?: string | null; detail?: string; checked?: boolean | null })[]; menu: PluginChoice[] }
  | { type: "markdown"; text: string }
  | { type: "chart"; label: string; points: { label: string; value: number }[] }
  | { type: "table"; columns: string[]; rows: string[][] }
  | { type: "form"; id: string; label: string; inline?: boolean; inputs: PluginInput[] }
  | { type: "button"; id: string; label: string }
  | { type: "mcp_app"; uri: string; title?: string; height?: number; full_bleed?: boolean };
export interface PluginPanelData { badge?: number; text: string; fields: Record<string, string>; blocks?: PluginBlock[] }
export interface PluginInteraction { id: string; values: Record<string, string> }
/** Um grupo de contagens (tempos em microssegundos). `solo` e os que vêm depois são só dos pedidos atendidos sem outro ao mesmo tempo. */
export interface PluginCalls {
  count: number; errors: number; total_us: number; max_us: number;
  canceled?: number; solo?: number; solo_us?: number; http_calls?: number; http_us?: number;
}
export interface PluginDiagnostics {
  methods: Record<string, PluginCalls>;
  /** Por domínio; vazio é o que não está liberado. */
  http?: Record<string, PluginCalls>;
  versions?: Record<string, PluginCalls>;
  life?: { start?: number; crash?: number; start_failed?: number };
  usage: { rss_bytes: number; cpu_ms: number } | null;
  protocol: { version: string; capabilities: string[] } | null;
  next: string | null;
  pending: number;
  dropped: number;
  history: { at: string; finished: string; status: "ok" | "retry" | "sent"; delivery_id: string }[];
}

export type PluginMenuContext =
  | { surface: "project"; project_id: string }
  | { surface: "session"; project_id: string; resource: { kind: "session"; agent: AgentKind; id: string } }
  | { surface: "file"; project_id?: string; resource: { kind: "file"; path: string } };

export type PluginSurface =
  | "dashboard"
  | "chat"
  | "message"
  | "task_details"
  | "composer_toolbar"
  | "composer_chip"
  | "chat_header"
  | "chat_banner"
  | "turn_footer"
  | "settings_section";

export interface PluginAction {
  navigation?: boolean;
  /** No app desktop, a tela é o navegador da própria janela. Só vale num plugin `embedded`. */
  native_browser?: boolean;
  icon?: "list_checks" | "notebook" | "calendar" | "timer" | "puzzle" | "globe" | "pencil_ruler" | "files" | "git_branch" | "search";
  /** Aceito, mas sem lugar próprio no app: a tela que só tem ele aparece no menu do topo. */
  sidebar?: boolean;
  badge?: boolean;
  window?: boolean;
  /** O lado em que a janela aparece. Sem ele, à direita. */
  side?: "left" | "right";
  id: string;
  label: string;
  location: "palette" | "project" | "file" | "session" | "task" | "screen" | PluginSurface;
}

export interface PluginInfo {
  actions?: PluginAction[];
  id: string;
  status: PluginStatus;
  error?: string;
  dir: string;
  manifest?: PluginManifest;
  has_settings: boolean;
  /** Os segredos do manifesto que já têm valor. O valor nunca vem. */
  filled_secrets?: string[];
  /** Já vem com o app: sem pasta, aprovação nem extensões. */
  embedded?: boolean;
  enabled: boolean;
  approved?: PluginApproval;
  approved_at?: string;
  changes: PluginChange[];
  /** Resumo SHA-256 do conteúdo atual da pasta (sem `data/`): a origem do que roda. */
  digest?: string;
  /** O conteúdo mudou desde a aprovação, com o mesmo manifesto (não pede aprovação; o daemon reinicia o processo). */
  content_changed?: boolean;
  /** Estado de execução (o hospedeiro do daemon). */
  runtime: PluginRuntime;
  /** Motivo, em `blocked` e `crashed`. Texto do daemon (pode citar o que o plugin escreveu). */
  runtime_reason?: string;
}

/** Campo do esquema de configurações de um plugin (formato fechado; sem campo secreto). */
export interface PluginSettingField {
  key: string;
  label: string;
  /** `projects` guarda ids de projetos e `labels`, etiquetas de tarefa. */
  type: "text" | "number" | "boolean" | "select" | "projects" | "labels";
  options?: { value: string; label: string }[];
  default?: unknown;
  description?: string;
  /** Só vale na configuração de um projeto. */
  project_only?: boolean;
}

export interface PluginConfig {
  schema: { fields: PluginSettingField[] } | null;
  values: Record<string, unknown>;
}

/** O código de um plugin instalado (`GET /api/plugins/{id}/source`). */
export interface PluginSource {
  digest: string;
  truncated: boolean;
  /** Sem `text`: um binário, um link ou um arquivo grande demais. */
  files: { path: string; bytes: number; text?: string; link?: string }[];
}

export interface PluginLogLine {
  at: string;
  /** `stderr` (saída de erro do processo), `plugin` (método `log`) ou `host` (avisos do daemon). */
  stream: string;
  /** Nível do método `log`: `debug`, `info`, `warn` ou `error`. */
  level?: string;
  line: string;
}

/**
 * Saúde do daemon (`GET /health`). Os campos além de `ok`/`version` faltam em daemons antigos e sem o
 * token mestre. É o que a aba Sistema relê a toda hora; o resto fica em `SystemInfo`.
 */
export interface DaemonHealth {
  ok: boolean;
  version: string;
  uptime_secs?: number;
  tasks?: { running: number; queued: number; processes: number } | null;
  /** Clientes ouvindo o barramento (WebSockets, plugins, esperas). */
  subscribers?: number | null;
  /** Mensagens perdidas por ouvintes lentos desde a subida. */
  bus_lagged?: number | null;
  db_bytes?: number | null;
  /** Soma das linhas de log que nenhum parser reconheceu. */
  unknown_lines?: number | null;
  formats?: FormatStats[] | null;
  terminals?: number;
  /** Serviços com processo. */
  services?: number;
  /** O que ainda vai acontecer sozinho: agendamentos, bots com gatilho, workflows no meio e esperas. */
  automations?: number | null;
  /** Quem abriu o daemon: o app só encerra e troca o que ele mesmo abriu (ADR 0112). */
  started_by?: "app" | "cli";
  /** Já recebeu o pedido de parar, e ainda responde enquanto encerra os serviços e as tarefas. */
  stopping?: boolean;
}

/** Consumo de um processo (`GET /usage`): `null` onde o daemon não sabe medir. */
export interface ProcessUsage {
  /** Memória residente (RSS), em bytes. */
  rss_bytes: number | null;
  /** CPU em porcentagem de um núcleo (passa de 100 com vários); `null` na primeira amostra. */
  cpu_percent: number | null;
}

/** Consumo de um serviço: a soma do grupo de processos dele. */
export interface ServiceUsage extends ProcessUsage {
  processes: number | null;
}

/** Memória e CPU do daemon e dos serviços com processo (`GET /usage`), medidos no pedido. */
export interface ResourceUsage {
  daemon: ProcessUsage;
  /** Pelo id do serviço; só os que têm processo. */
  services: Record<string, ServiceUsage>;
  sampled_at: string;
}

/** Um executável que o daemon procura: o pedido (variável ou nome padrão), a origem e o que achou. */
export interface ToolBinary {
  requested: string;
  source: BinarySource;
  env_var: string;
  path: string | null;
}

export interface SystemTools {
  integrations: ToolCheck[];
  editor: { command: string; path: string | null } & Partial<Omit<ToolBinary, "path">>;
}

/** Um programa de que as instruções de instalação dependem. */
export interface SetupTool {
  path: string | null;
  /** Instalado, mas fora do PATH do daemon, que abriu antes. */
  needs_restart: boolean;
}

/** `GET /setup/tools`: o que há neste computador para instalar o resto. */
export interface SetupTools {
  /** `linux` ou `windows`. */
  os: string;
  git: SetupTool;
  npm: SetupTool;
  winget: SetupTool;
}

/** Estado de execução de um serviço (só na memória do daemon). */
export type ServiceStatus = "stopped" | "preparing" | "starting" | "running" | "ready" | "stopping" | "exited";

/** Um serviço nas respostas de `/services*`: a configuração mais o estado de execução, achatados. */
export type Service = ServiceConfig & {
  status: ServiceStatus;
  /** Da última execução: `exited`, ou `stopped` depois de um stop (morte por sinal vem como 1). */
  exit_code: number | null;
  /** PID do shell, que também é o do grupo de processos; só enquanto há processo. */
  pid: number | null;
  /** Porta que o serviço anunciou no log (pelos perfis de linguagem), só enquanto há processo. */
  port: number | null;
  /** Início da última execução neste daemon; `null` se não rodou desde que ele subiu. */
  started_at: string | null;
  /** A tarefa que subiu a última execução pelas ferramentas MCP (ADR 0032); `null` se foi o usuário. */
  started_by: string | null;
};

/** Um serviço do projeto com o estado da execução de uma tarefa, na worktree dela (`/tasks/{id}/services*`). */
export type TaskService = Service & { task_id: string };

export interface TerminalTarget {
  /** `null`: shell do usuário, só em pastas de projetos ou de tarefas. */
  agent: AgentKind | null;
  cwd: string;
  session_id: string | null;
  /** Tarefa aberta no terminal: o daemon tira dela agent, pasta e sessão e abre um turno com o MCP dela. */
  task_id?: string | null;
}

export interface TerminalInfo extends TerminalTarget {
  id: string;
  exit_code: number | null;
  task_id: string | null;
}

/** Um comando que o usuário executou pela conversa e o agent ainda não recebeu. */
export interface TaskCommand {
  id: string;
  terminal_id: string;
  command: string;
  cwd: string;
  state: "running" | "done" | "closed" | "not_run";
  exit_code: number | null;
  output: string;
  truncated: boolean;
  /** Já foi numa mensagem, ainda rodando: volta a ir quando acabar. */
  told: boolean;
  /** Vai sozinho quando acabar; os outros esperam a próxima mensagem. */
  auto: boolean;
  /** O agent já o recebeu inteiro. */
  sent: boolean;
  /** Não vai ao agent, a menos que o usuário peça. */
  held: boolean;
  /** Interrompido pelo botão da conversa. */
  stopped: boolean;
  /** O bloco de onde ele saiu, no nome que o app deu ao executar. */
  block: string | null;
  elapsed_ms: number;
  /** Acabou e vai sozinho daqui a este tempo. */
  sends_in_ms: number | null;
  /** O que ele espera do usuário no terminal: uma senha, ou a tela toda (`vim`). */
  needs: "password" | "screen" | null;
}

/** Quem recebe o resultado de um comando executado pela conversa, e como. */
export interface CommandReport {
  task_id: string;
  max_chars: number;
  auto: boolean;
  enter_turn: boolean;
  hold: boolean;
  block: string;
}

/** A mensagem que continua uma sessão local (`POST /sessions/{agent}/{id}/continue`). */
export interface ContinueSessionInput {
  prompt: string;
  autonomy: Autonomy;
  chat?: boolean;
  /** Outra CLI: ela recebe o histórico da sessão como contexto. */
  to?: AgentKind;
  /** Vazios: o padrão da CLI. */
  model?: string;
  effort?: string;
  /** Nomes devolvidos por `uploadPendingAttachment`. */
  attachments?: string[];
}

/** De onde vêm as linhas de uso (`?source=`). */
export type UsageSource = "tasks" | "sessions" | "all";

/** Token com escopo da API, para um sistema externo (`GET /tokens`; nunca traz o valor nem o hash).
 * Escrito à mão: o tipo do Rust (`av_core::store::ApiToken`) não é exportado pelo ts-rs. */
export interface ApiToken {
  id: string;
  name: string;
  scopes: string[];
  created_at: string;
  last_used_at: string | null;
}

/** Um escopo da API (`GET /scopes`), com a descrição do daemon. */
export interface ApiScope {
  name: string;
  description: string;
}

/** Resposta de `POST /tokens`: o único momento em que o valor (`token`) aparece. */
export interface CreatedApiToken {
  id: string;
  name: string;
  scopes: string[];
  created_at: string;
  token: string;
}

/** Mudanças de `meta` em `PUT /tasks/{id}/meta`: `set` grava, `unset` apaga. */
export interface TaskMetaChange {
  set?: Record<string, string>;
  unset?: string[];
}

/** Pacote portátil de presets e configurações (`GET /config/export`); o daemon valida na importação. */
export type ConfigBundle = { version: number; presets: unknown[] };

/** Filtros da estimativa; vazios ficam de fora. */
export interface EstimateQuery {
  agent?: AgentKind | null;
  model?: string | null;
  preset_id?: string | null;
  project?: string | null;
}

export const DAEMON_ADDR: string = import.meta.env.VITE_AV_ADDR ?? "127.0.0.1:7317";

/**
 * Credencial da API do daemon (token mestre). No app desktop o shell entrega o token pelo comando
 * `daemon_token` e o app fala direto com o daemon. No navegador (`pnpm dev`), o proxy do Vite
 * (`vite.config.ts`) lê o arquivo `token` e põe o cabeçalho em cada pedido: o app usa caminhos
 * relativos e o token nunca chega ao JavaScript.
 */
const direct = (): boolean => tauri() !== undefined;
const base = (): string => (direct() ? `http://${DAEMON_ADDR}/api` : "/api");
const wsBase = (): string => (direct() ? `ws://${DAEMON_ADDR}/api` : `ws://${window.location.host}/api`);

let token: string | null = null;
let tokenLoad: Promise<void> | null = null;

/** Busca o token no shell do desktop (uma vez). No navegador não há o que buscar. */
function loadToken(): Promise<void> {
  tokenLoad ??= (async () => {
    const desktop = tauri();
    if (!desktop) return;
    try {
      token = await (earlyToken() ?? desktop.core.invoke<string>("daemon_token"));
    } catch {
      // Shell sem o comando: os pedidos saem sem credencial e o daemon responde 401 com o motivo.
      token = null;
    }
  })();
  return tokenLoad;
}

/** Cabeçalho `Authorization` dos pedidos HTTP, quando o app tem o token. */
async function authHeaders(): Promise<Record<string, string>> {
  await loadToken();
  return token ? { Authorization: `Bearer ${token}` } : {};
}

/** Subprotocolos de um WebSocket do daemon: `av.v1` e, com o token, `av.token.<token>` (o navegador
 *  não manda cabeçalho num WebSocket). O daemon responde com `av.v1`. */
function wsProtocols(): string[] {
  return token ? ["av.v1", `av.token.${token}`] : ["av.v1"];
}

/** Para os testes: esquece o token buscado. */
export function resetDaemonAuth(): void {
  token = null;
  tokenLoad = null;
}

export class ApiError extends Error {
  /** `code`: o nome estável do erro que o daemon manda junto do texto. */
  constructor(message: string, readonly status: number, readonly code?: string) {
    super(message);
  }
}

/**
 * Erros do daemon cujo texto é sempre o mesmo, traduzidos pelo `code`. Os outros (`invalid`,
 * `conflict`, `internal`) dizem o que houve no próprio texto, que o daemon escreve em português.
 */
const ERROR_CODES = new Set([
  "task_not_found",
  "task_not_running",
  "task_busy",
  "permission_not_open",
  "project_not_found",
  "preset_not_found",
  "service_not_found",
  "job_not_found",
  "unauthorized",
  "plugin_not_found",
  "approval_mismatch",
  "plugin_not_enabled",
  "bot_not_found",
  "schedule_not_found",
  "preference_not_found",
  "workflow_not_found",
  "link_in_use",
  "model_blocked",
  "start_unknown",
  // As outras máquinas (ADR 0126). O que leva o motivo dela (`denied`, `busy`, `machine_refused`...) fica como veio.
  "bad_addr",
  "addr_needed",
  "machines_off",
  "not_listening",
  "machine_not_found",
  "catalog_not_found",
  "remote_task_not_found",
  "offline",
  "machine_offline",
  "machine_timeout",
  "not_accepted",
  "detached",
  "already_sent",
  "action_not_found",
  "not_unsure",
  "not_joined",
  "not_shared",
]);

/** Monta o erro de uma resposta recusada: JSON do daemon (`error` e `code`) ou texto puro do axum. */
function apiError(raw: string, status: number): ApiError {
  let message: string | undefined;
  let code: string | undefined;
  try {
    const body = JSON.parse(raw) as { error?: string; code?: string };
    message = body.error;
    code = body.code;
  } catch {
    message = raw.trim().slice(0, 300) || undefined;
  }
  if (code && ERROR_CODES.has(code)) message = i18next.t(`error.code.${code}`);
  return new ApiError(message ?? i18next.t("error.daemonResponse", { status }), status, code);
}

/** O `fetch` ao daemon. Sem resposta, o navegador só diz "Failed to fetch", em inglês; o cancelamento passa como veio. */
async function send(url: string, init?: RequestInit): Promise<Response> {
  try {
    return await fetch(url, init);
  } catch (cause) {
    if (!(cause instanceof TypeError)) throw cause;
    throw new Error(i18next.t("error.network"), { cause });
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  // Na abertura, o `public/boot.js` já pediu os primeiros. Se um falhou, o pedido normal conta o motivo.
  const read = !init?.method && !init?.body;
  const resp = (read ? await takeEarlyResponse(path)?.catch(() => undefined) : undefined) ?? await send(`${base()}${path}`, {
    ...init,
    headers: { ...(init?.body ? { "Content-Type": "application/json" } : {}), ...(await authHeaders()) },
  });
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    throw apiError(await resp.text().catch(() => ""), resp.status);
  }
  const text = await resp.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

/** O texto de um workflow com os problemas dele. `hash` volta em `base` ao gravar. */
export interface WorkflowText {
  name: string;
  source: string;
  hash: string;
  diagnostics: WorkflowDiagnostic[];
}

/** Uma ferramenta de plugin que um passo `tool` pode chamar, como o plugin a descreve (conteúdo não confiável). */
export interface WorkflowTool {
  /** `<plugin>__<ferramenta>`. */
  name: string;
  title?: string;
  description?: string;
  inputSchema: { type?: string; properties?: Record<string, { type?: string; description?: string; enum?: unknown[] }>; required?: string[] };
}

export interface WorkflowTools {
  tools: WorkflowTool[];
  /** O que ficou de fora e por quê (plugin desligado no projeto, ferramentas não liberadas). */
  skipped: { source: string; tool?: string; reason: string }[];
}

/** O recorte da lista de execuções. */
export interface WorkflowRunQuery {
  project?: string;
  status?: WorkflowRunStatus;
  /** Só as que ainda não acabaram. */
  open?: boolean;
  /** Só as pedidas por este agendamento ou bot. */
  origin?: string;
  limit?: number;
}

/** O que a pessoa responde a uma confirmação. */
export type WorkflowDecision = "approve" | "redo" | "reject";

export interface UsageHistoryScope {
  source: "tasks" | "sessions" | "all";
  from: string;
  to: string;
}

export type UsageHistorySummary = Pick<UsageHistory, "deliveries" | "coverage" | "work">;
export type UsageAttemptsPage = Pick<UsageHistory, "attempts" | "more_attempts">;

async function exportUsageHistory(scope: UsageHistoryScope): Promise<string> {
  const { source, from, to } = scope;
  const response = await send(`${base()}/stats/usage/export?${new URLSearchParams({ source, from, to })}`, {
    headers: await authHeaders(),
  });
  if (!response.ok) throw apiError(await response.text().catch(() => ""), response.status);
  return response.text();
}

/** A conversa da tarefa em Markdown (`GET /tasks/{id}/export`). */
async function exportTask(id: string, tools: boolean): Promise<string> {
  const resp = await send(`${base()}/tasks/${id}/export?tools=${tools}`, { headers: await authHeaders() });
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    throw apiError(await resp.text().catch(() => ""), resp.status);
  }
  return resp.text();
}

/** Guarda um arquivo de qualquer tipo para anexar a uma mensagem (`POST /tasks/{id}/attachments`). */
/** `?name=` com o nome do arquivo (o daemon o limpa e usa no nome guardado). */
const attachmentQuery = (file: Blob) => (file instanceof File && file.name ? `?name=${encodeURIComponent(file.name)}` : "");

async function uploadAttachment(id: string, file: Blob): Promise<Attachment> {
  const resp = await send(`${base()}/tasks/${id}/attachments${attachmentQuery(file)}`, {
    method: "POST",
    body: file,
    headers: { "Content-Type": file.type || "application/octet-stream", ...(await authHeaders()) },
  });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return (await resp.json()) as Attachment;
}

/** Guarda um arquivo para a primeira mensagem de uma tarefa ainda não enviada (`POST /attachments`). */
async function uploadPendingAttachment(file: Blob): Promise<Attachment> {
  const resp = await send(`${base()}/attachments${attachmentQuery(file)}`, {
    method: "POST",
    body: file,
    headers: { "Content-Type": file.type || "application/octet-stream", ...(await authHeaders()) },
  });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return (await resp.json()) as Attachment;
}

/** Guarda a imagem de um avatar (PNG, JPEG ou WebP, até 1 MiB) e devolve o id (`POST /avatars`). */
async function uploadAvatar(file: Blob): Promise<{ id: string }> {
  const resp = await send(`${base()}/avatars`, {
    method: "POST",
    body: file,
    headers: { "Content-Type": file.type || "application/octet-stream", ...(await authHeaders()) },
  });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return (await resp.json()) as { id: string };
}

/** A imagem de um avatar enviado (`GET /avatars/{id}`); vem com o token, por isso não vai direto no `src`. */
async function avatarBlob(id: string): Promise<Blob> {
  const resp = await send(`${base()}/avatars/${encodeURIComponent(id)}`, { headers: await authHeaders() });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return resp.blob();
}

/** O arquivo de um anexo, para mostrar (`GET /tasks/{id}/attachments/{name}`). */
async function fileImage(path: string): Promise<Blob> {
  const resp = await send(base() + path, { headers: await authHeaders() });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return resp.blob();
}

async function attachmentBlob(id: string, name: string): Promise<Blob> {
  const resp = await send(`${base()}/tasks/${id}/attachments/${encodeURIComponent(name)}`, { headers: await authHeaders() });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return resp.blob();
}

/** Uma imagem do item que precisa do login da fonte (`GET /projects/{id}/work-items/{item}/image`). */
async function workItemImage(projectId: string, provider: IntegrationProvider, id: string, url: string): Promise<Blob> {
  const query = new URLSearchParams({ provider, url });
  const resp = await send(`${base()}/projects/${projectId}/work-items/${encodeURIComponent(id)}/image?${query}`, {
    headers: await authHeaders(),
  });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return resp.blob();
}

/** Uma imagem de fora citada numa resposta do agent, baixada pelo daemon (`GET /tasks/{id}/remote-image`). */
async function taskRemoteImage(id: string, url: string): Promise<Blob> {
  const resp = await send(`${base()}/tasks/${id}/remote-image?${new URLSearchParams({ url })}`, { headers: await authHeaders() });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return resp.blob();
}

async function storeImage(sha256: string): Promise<Blob> {
  const resp = await send(`${base()}/store/media/${encodeURIComponent(sha256)}`, { headers: await authHeaders() });
  if (!resp.ok) throw apiError(await resp.text().catch(() => ""), resp.status);
  return resp.blob();
}

/** O diff inteiro da worktree para `git apply` (`GET /tasks/{id}/patch`), nos bytes originais: pode não ser UTF-8. */
async function taskPatch(id: string): Promise<Blob> {
  const resp = await send(`${base()}/tasks/${id}/patch`, { headers: await authHeaders() });
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    throw apiError(await resp.text().catch(() => ""), resp.status);
  }
  return resp.blob();
}

/** As tarefas do filtro em CSV (`GET /tasks/export.csv`), com BOM para o Excel. */
async function exportTasksCsv(filter: TaskFilter, sep: "," | ";"): Promise<string> {
  const params = filterParams(filter, new URLSearchParams({ sep }));
  const resp = await send(`${base()}/tasks/export.csv?${params}`, { headers: await authHeaders() });
  if (!resp.ok) {
    // As recusas do axum (JSON que não bate com o tipo, de um daemon de outra versão) vêm em texto puro.
    throw apiError(await resp.text().catch(() => ""), resp.status);
  }
  return resp.text();
}

/** Subpastas de uma pasta do host, para o navegador de pastas de **Adicionar projeto** (`GET /projects/browse`). */
export interface DirListing {
  path: string;
  parent: string | null;
  dirs: { name: string; path: string }[];
  /** Os `.code-workspace` do VS Code na pasta. */
  workspaces: { name: string; path: string }[];
}

/** O que a importação de um `.code-workspace` fez: `added` projetos novos; `missing`, as pastas que não existem aqui. */
export interface WorkspaceImport {
  workspace: Workspace;
  added: number;
  missing: string[];
}

/** Projeto achado dentro de uma pasta; `git` falso: só tem manifesto (`package.json`, `pom.xml`...). */
export interface DiscoveredProject {
  name: string;
  path: string;
  git: boolean;
}

/** Projetos dentro de uma pasta do host (`GET /projects/discover`); a própria pasta não entra. */
export interface ProjectDiscoveryResult {
  path: string;
  projects: DiscoveredProject[];
  truncated: boolean;
}

/** Item da lista de uma fonte, com o nível em que ele entra no planejamento do projeto. */
export interface ListedWorkItem extends WorkItem {
  plan_kind?: PlannedWorkKind;
}

export type ContextRef = { kind: "project_file"; projectId: string; path: string } | { kind: "git" } | { kind: "task"; id: string }
  | { kind: "work_item"; provider: IntegrationProvider; id: string } | { kind: "pull"; number: number } | { kind: "plugin_item"; provider: IntegrationProvider; id: string };

/** Um pull request do repositório do projeto (`GET /projects/{id}/pulls`). */
export interface ProjectPull { number: number; title: string | null; branch: string }

export interface PlanState {
  decisions?: string[];
  verifying?: boolean;
  stages?: Record<string, "delivered" | "reviewing" | "changes" | "integrating">;
  /** A ficha da última revisão de cada item, se o revisor a registrou. */
  reviews?: Record<string, { reviewer: string; form: ReviewForm }>;
  steps?: { at: string; action: "initial" | "retry" | "answer" | "correction" | "fallback"; item: string; agent: string }[];
  /** O que o registro de desfechos guarda sobre as tarefas do plano: entrega, aceite, devolução, suíte e revisão. */
  outcomes?: { at: string; item: string; agent: AgentKind | null; execution: string | null;
    event: "delivered" | "accepted" | "changes" | "reopened" | "check_passed" | "check_failed" | "review_approved" | "review_changes" }[];
  version: string;
  policy: { paused: boolean; cancelled?: boolean; check: string | null };
  lead: PlannedWorkItem;
  items: PlannedWorkItem[];
  tasks: { id: string; parent: string | null; agent: AgentKind; role: string | null; status: TaskStatus; turns: number;
    asking?: boolean; /** O começo da pergunta com que o turno acabou. */ question?: string | null; tool?: { name: string; at: string } | null; worktree?: WorktreeState | null;
    review: string | null; cost: number | null; previous: string | null; branch: string | null; commit: string | null }[];
  history: { at: string; detail: { action: string; value?: string | number; ok?: boolean; command?: string; target?: string } }[];
  spent: number;
  unknown: boolean;
  required: boolean;
  verified: boolean;
  proof: { ok: boolean; command?: string; stamp?: string; code?: number | null } | null;
  next: string;
  profile?: OrchestrationProfile;
  finish_runs?: PlanStageRun[];
}

/** A edição de um item da proposta do assistente. O pai e o tipo do item não mudam. */
export type PlanProposalFields = Pick<PlannedWorkItem,
  "title" | "description" | "criteria" | "dependencies" | "review_required" | "integration_required">;
export type PlanProposalEdit = PlanProposalFields & { version: number };

export interface LiveSessionInfo {
  task_id: string;
  agent: AgentKind;
  title: string;
  busy: boolean;
  idle_secs: number;
  serial: number;
}

export interface LiveSessionsResponse {
  sessions: LiveSessionInfo[];
  limit: number;
  idle_secs: number;
}

export const api = {
  /** Espera o token do desktop; o `main.tsx` chama antes de montar, para os WebSockets já o terem. */
  ready: loadToken,
  wsProtocols,
  exportTask,
  taskPatch,
  exportTasksCsv,
  health: () => request<DaemonHealth>("/health"),
  /** Encerra o daemon e tudo o que roda nele. Responde antes de parar. */
  shutdown: () => request<{ ok: boolean }>("/shutdown", { method: "POST" }),
  systemTools: () => request<SystemTools>("/system/tools"),
  setupTools: () => request<SetupTools>("/setup/tools"),
  /** O que não está bem agora. `check` confere antes as CLIs e os logins: abre processos e leva segundos. */
  problems: (check = false) => request<ProblemReport>(check ? "/problems?check=true" : "/problems"),
  system: () => request<SystemInfo>("/system"),
  logs: ({ file, level, q, limit }: LogsQuery = {}) => {
    const params = new URLSearchParams();
    if (file) params.set("file", file);
    if (level) params.set("level", level);
    if (q?.trim()) params.set("q", q.trim());
    if (limit) params.set("limit", String(limit));
    return request<LogsPage>(`/logs?${params}`);
  },
  liveSessions: () => request<LiveSessionsResponse>("/system/live-sessions"),
  closeLiveSession: (id: string) => request<{ closed: boolean }>(`/system/live-sessions/${id}/close`, { method: "POST" }),
  closeIdleLiveSessions: () => request<{ closed: number }>("/system/live-sessions/close-idle", { method: "POST" }),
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
  /** `account` é a conta do Claude Code de quem é o catálogo; sem ela, a principal. */
  models: (kind: AgentKind, account?: string | null, signal?: AbortSignal) =>
    request<ModelInfo[]>(`/agents/${kind}/models${accountQuery(account)}`, { signal }),
  runDefaults: () => request<SavedRunDefaults>("/run-defaults"),
  /** `onlyIfUnset`: os padrões que este app guardava no navegador, que não passam por cima dos do daemon. */
  saveRunDefaults: (defaults: RunDefaults, onlyIfUnset = false) =>
    request<SavedRunDefaults>("/run-defaults", { method: "PUT", body: JSON.stringify({ defaults, ...(onlyIfUnset ? { only_if_unset: true } : {}) }) }),
  /** As preferências da interface, iguais em todas as janelas (ADR 0127). Use por `lib/settings-sync.ts`. */
  appSettings: () => request<AppSettings>("/app-settings"),
  /** `onlyIfUnset`: só os campos que o daemon ainda não tem. */
  saveAppSettings: (set: Record<string, unknown>, onlyIfUnset = false) =>
    request<AppSettings>("/app-settings", { method: "PUT", body: JSON.stringify({ set, only_if_unset: onlyIfUnset }) }),
  appWallpaper: () => request<AppWallpaper>("/app-wallpaper"),
  saveAppWallpaper: (data: string, onlyIfUnset = false) =>
    request<AppWallpaperSaved>("/app-wallpaper", { method: "PUT", body: JSON.stringify({ data, only_if_unset: onlyIfUnset }) }),
  removeAppWallpaper: () => request<AppWallpaperSaved>("/app-wallpaper", { method: "DELETE" }),
  /** Com que CLI, conta, modelo e esforço uma tarefa enviada agora rodaria, e de onde sai cada um. */
  runChoice: ({ cwd, presetId, agent }: { cwd?: string | null; presetId?: string | null; agent?: AgentKind | null }) => {
    const params = new URLSearchParams();
    if (cwd) params.set("cwd", cwd);
    if (presetId) params.set("preset_id", presetId);
    if (agent) params.set("agent", agent);
    return request<RunChoice>(`/run-choice?${params}`);
  },
  dashboardTasks: () => request<TaskSummary[]>("/tasks/dashboard"),
  tasks: (limit = 200, before?: string, filter: TaskFilter = {}) => {
    const params = filterParams(filter, new URLSearchParams({ limit: String(limit) }));
    if (before) params.set("before", before);
    return request<Task[]>(`/tasks?${params}`);
  },
  task: (id: string) => request<Task>(`/tasks/${id}`),
  /** A tarefa raiz e todas as subtarefas delegadas a partir dela, da mais antiga à mais nova. */
  taskTree: (id: string) => request<Task[]>(`/tasks/${id}/tree`),
  /** Os subagentes que a CLI abriu na tarefa, do histórico dela. */
  taskSubagents: (id: string) => request<CliSubagent[]>(`/tasks/${id}/subagents`),
  taskSubagentConversation: (id: string, subagent: string) =>
    request<ConversationEvent[]>(`/tasks/${id}/subagents/${encodeURIComponent(subagent)}`),
  taskCounts: (filter: TaskFilter = {}) => {
    const params = filterParams(filter).toString();
    return request<TaskCounts>(`/tasks/counts${params ? `?${params}` : ""}`);
  },
  /** Uso dos últimos `days` dias, agrupado no fuso do navegador, com os ids para não repetir tarefas ao somar (`usageCounter`). */
  usage: (days: number, source: UsageSource = "tasks") =>
    request<UsageRow[]>(
      `/stats/usage?days=${days}&tz_offset=${-new Date().getTimezoneOffset()}&subjects=true${source === "tasks" ? "" : `&source=${source}`}`,
    ),
  /**
   * O contexto por turno: as tarefas que mais crescem desde `from` e, com `task`, a série dela. `parts: "last"` traz só a composição do
   * último turno; sem ele, a de todos.
   */
  contextHistory: ({ from, project, task, limit, parts }: { from?: string; project?: string; task?: string; limit?: number; parts?: "last" }) =>
    request<ContextHistory>(`/stats/context?${new URLSearchParams({
      ...(from ? { from } : {}), ...(project ? { project } : {}), ...(task ? { task } : {}), ...(limit ? { limit: String(limit) } : {}), ...(parts ? { parts } : {}),
    })}`),
  exportUsageHistory,
  usageHistorySummary: ({ source, from, to }: UsageHistoryScope) =>
    request<UsageHistorySummary>(`/stats/usage/history?${new URLSearchParams({ source, from, to, limit: "1" })}`),
  /** Uma página das tentativas do histórico, da mais nova para a mais antiga. */
  usageAttempts: ({ source, from, to }: UsageHistoryScope, offset: number, limit: number) =>
    request<UsageAttemptsPage>(`/stats/usage/history?${new URLSearchParams({
      source, from, to, offset: String(offset), limit: String(limit),
    })}`),
  purgeUsageHistory: (scope: UsageHistoryScope) =>
    request<UsagePurged>("/stats/usage/purge", {
      method: "POST", body: JSON.stringify({ ...scope, confirm: true }),
    }),
  /** Abre o job `usage.recalculate`; o `result` dele é um `UsageRecalculated`. */
  recalculateUsageHistory: () =>
    request<Job>("/stats/usage/recalculate", {
      method: "POST", body: JSON.stringify({ confirm: true }),
    }),
  search: (q: string, limit = 50, signal?: AbortSignal, project?: string) =>
    request<SearchResult[]>(`/search?${new URLSearchParams({ q, limit: String(limit), ...(project ? { project } : {}) })}`, { signal }),
  /** Apaga (ou, com `dryRun`, conta) tarefas encerradas há mais de `days` dias. */
  prune: (days: number, includeReview: boolean, dryRun: boolean) =>
    request<PruneReport>("/tasks/prune", {
      method: "POST",
      body: JSON.stringify({ days, include_review: includeReview, dry_run: dryRun }),
    }),
  /** Continua uma sessão local da CLI como tarefa (ou chat do painel, com `chat`) do daemon, na pasta da sessão. */
  continueSession: (agent: AgentKind, sessionId: string, body: ContinueSessionInput) =>
    request<Task>(`/sessions/${agent}/${encodeURIComponent(sessionId)}/continue`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  /** Primeira linha de `<cli> --version`; `refresh` ignora o cache de 10 min do daemon. */
  agentVersion: (kind: AgentKind, refresh = false) =>
    request<{ version: string }>(`/agents/${kind}/version${refresh ? "?refresh=true" : ""}`),
  /** Login da CLI pelo comando de status dela; abre processos a cada chamada (só a pedido do assistente). */
  agentLogin: (kind: AgentKind) => request<AgentLogin>(`/agents/${kind}/login`),
  /** Fixa/desafixa, anota e etiqueta a tarefa (`labels` substitui a lista inteira). */
  annotateTask: (id: string, body: AnnotateBody) =>
    request<Task>(`/tasks/${id}/annotate`, { method: "POST", body: JSON.stringify(body) }),
  /** Etiquetas em uso, das mais usadas às menos usadas. */
  labels: () => request<LabelCount[]>("/labels"),
  /** Worktrees abertas (com tamanho) e pastas órfãs na pasta de worktrees do daemon. */
  worktrees: () => request<WorktreeReport>("/worktrees"),
  /** O que o merge de cada worktree aberta encontraria agora (só o token mestre). */
  worktreeChecks: () => request<WorktreeCheck[]>("/worktrees/checks"),
  /** O que há em cada worktree em revisão, e o que já morreu (ADR 0124). */
  worktreeTriage: () => request<TriageReport>("/worktrees/triage"),
  /** Descarta as marcadas, com uma cópia de cada uma antes. */
  buryWorktrees: (picks: TriagePick[]) =>
    request<TriageOutcome[]>("/worktrees/triage/discard", { method: "POST", body: JSON.stringify({ picks }) }),
  /** Abre uma tarefa só de leitura por laudo. Gasta do plano. */
  askOpinions: (ids: string[], level: ModelLevel) =>
    request<Task[]>("/worktrees/triage/opinions", { method: "POST", body: JSON.stringify({ ids, level }) }),
  /** Tokens com escopo da API (só o token mestre lista, cria e revoga). */
  tokens: () => request<ApiToken[]>("/tokens"),
  /** Os escopos que o daemon conhece, na ordem dele (`scopes::ALL`). */
  scopes: () => request<ApiScope[]>("/scopes"),
  createToken: (name: string, scopes: string[]) =>
    request<CreatedApiToken>("/tokens", { method: "POST", body: JSON.stringify({ name, scopes }) }),
  revokeToken: (id: string) => request<void>(`/tokens/${id}`, { method: "DELETE" }),
  /** Feed durável de mudanças das tarefas depois do cursor `after` (o `next` da página anterior). */
  changes: (after = 0, limit?: number) =>
    request<TaskChanges>(`/changes?after=${after}${limit != null ? `&limit=${limit}` : ""}`),
  /** Grava e apaga chaves de `meta` da tarefa numa operação só. */
  setTaskMeta: (id: string, change: TaskMetaChange) =>
    request<Task>(`/tasks/${id}/meta`, { method: "PUT", body: JSON.stringify(change) }),
  connections: () => request<Connection[]>("/connections"),
  createConnection: (input: ConnectionInput) =>
    request<Connection>("/connections", { method: "POST", body: JSON.stringify(input) }),
  updateConnection: (name: string, input: ConnectionInput) =>
    request<Connection>(`/connections/${encodeURIComponent(name)}`, { method: "PUT", body: JSON.stringify(input) }),
  deleteConnection: (name: string) => request<void>(`/connections/${encodeURIComponent(name)}`, { method: "DELETE" }),
  /** Fala com a conexão da tela (salva ou não) e lista as ferramentas. */
  testConnection: (input: ConnectionInput) =>
    request<ConnectionTestResult>("/connections/test", { method: "POST", body: JSON.stringify(input) }),
  connectionCandidates: () => request<ConnectionCandidate[]>("/connections/import"),
  connectionUsage: (days: number) => request<ConnectionUsage>(`/connections/usage?days=${days}`),
  vault: () => request<VaultOverview>("/vault"),
  vaultHistory: (name: string) => request<{ events: VaultEvent[] }>(`/vault/${encodeURIComponent(name)}/history`),
  /** Define ou troca o valor. */
  setVaultSecret: (name: string, value: string) =>
    request<VaultEntry>(`/vault/${encodeURIComponent(name)}`, { method: "PUT", body: JSON.stringify({ value }) }),
  deleteVaultSecret: (name: string) =>
    request<{ name: string; used_by: VaultUse[] }>(`/vault/${encodeURIComponent(name)}`, { method: "DELETE" }),
  skills: () => request<Skill[]>("/skills"),
  skill: (name: string) => request<{ skill: Skill; content: string }>(`/skills/${encodeURIComponent(name)}`),
  createSkill: (body: { name: string; content: string; everywhere: boolean; terminal: boolean }) =>
    request<Skill>("/skills", { method: "POST", body: JSON.stringify(body) }),
  updateSkill: (name: string, body: { rename?: string; content?: string; everywhere?: boolean; terminal?: boolean }) =>
    request<Skill>(`/skills/${encodeURIComponent(name)}`, { method: "PUT", body: JSON.stringify(body) }),
  skillFile: (name: string, path: string) =>
    request<{ path: string; content: string }>(`/skills/${encodeURIComponent(name)}/file?path=${encodeURIComponent(path)}`),
  saveSkillFile: (name: string, path: string, content: string) =>
    request<void>(`/skills/${encodeURIComponent(name)}/file`, { method: "PUT", body: JSON.stringify({ path, content }) }),
  deleteSkill: (name: string) => request<void>(`/skills/${encodeURIComponent(name)}`, { method: "DELETE" }),
  skillCandidates: () => request<SkillCandidate[]>("/skills/import"),
  /** `path` escolhe a pasta quando o nome aparece em mais de uma; `target` importa com outro nome. */
  importSkill: (origin: string, name: string, opts: { path?: string; target?: string } = {}) =>
    request<Skill>("/skills/import", { method: "POST", body: JSON.stringify({ origin, name, ...opts }) }),
  cliLinks: () => request<CliLinks>("/hub/clis"),
  /** Baixa o `av` da versão do daemon, num job. */
  installAv: () => request<Job>("/hub/av", { method: "POST" }),
  /** `account` é a conta do Claude Code (`CliLink.account`); sem ela, a principal. */
  setCliSessionHooks: (agent: AgentKind, on: boolean, account?: string | null) =>
    request<CliLinks>(`/hub/clis/${agent}/hooks${accountQuery(account)}`, { method: on ? "POST" : "DELETE" }),
  setCliLink: (agent: AgentKind, on: boolean, account?: string | null) =>
    request<CliLinks>(`/hub/clis/${agent}${accountQuery(account)}`, { method: on ? "POST" : "DELETE" }),
  /** Instala, atualiza ou tira a skill do agent-vision na CLI, sem mexer no MCP. */
  setCliSkill: (agent: AgentKind, on: boolean, account?: string | null) =>
    request<CliLinks>(`/hub/clis/${agent}/skill${accountQuery(account)}`, { method: on ? "POST" : "DELETE" }),
  /** As ferramentas que a tarefa recebe agora e o que ficou de fora, com o motivo. */
  taskTools: (id: string) => request<ToolsReport>(`/tasks/${id}/tools`),
  pluginExtensions: (id: string) => request<Record<string, unknown>>(`/plugins/${encodeURIComponent(id)}/extensions`),
  setPluginExtensions: (id: string, policy: Record<string, unknown>) =>
    request<Record<string, unknown>>(`/plugins/${encodeURIComponent(id)}/extensions`, { method: "PUT", body: JSON.stringify(policy) }),
  pluginDiagnostics: (id: string) => request<PluginDiagnostics>(`/plugins/${encodeURIComponent(id)}/diagnostics`),
  /** Como estão os plugins ligados nas últimas 24 horas. */
  pluginUsage: () => request<PluginUsageReport>("/plugin-usage"),
  /** O uso de plugins e ferramentas para mandar num relato, sem nomes que o usuário escolheu. */
  diagnostics: () => request<Diagnostics>("/diagnostics"),
  setPluginUsageDays: (keep_days: number) => request<PluginUsageReport>("/plugin-usage", { method: "PUT", body: JSON.stringify({ keep_days }) }),
  pluginAction: (plugin: string, action: string, task_id?: string, screen = false, interaction?: PluginInteraction, context?: PluginMenuContext | { surface: PluginSurface; project_id?: string }) =>
    request<PluginPanelData>(`/plugins/${encodeURIComponent(plugin)}/actions/${encodeURIComponent(action)}`, {
      method: "POST", body: JSON.stringify({ task_id, screen, interaction, ...context }),
    }),
  /** A loja, vista por este app. Sem `refresh`, a resposta que o daemon guardou serve por algumas horas. */
  store: (refresh = false) => request<StoreView>(`/store${refresh ? "?refresh=true" : ""}`),
  /** Uma imagem da vitrine, conferida pelo daemon. */
  storeImage,
  /** Baixa e confere um pacote sem instalar. */
  tryPackage: (wanted: PackageRef) => request<PackageContent>("/store/try", { method: "POST", body: JSON.stringify(wanted) }),
  /** O que instalar faria aqui, com os textos inteiros. Não muda nada. */
  planPackage: (wanted: PackageInstall) => request<PackagePlan>("/store/plan", { method: "POST", body: JSON.stringify(wanted) }),
  installPackage: (wanted: PackageInstall) => request<InstalledPackage>("/store/install", { method: "POST", body: JSON.stringify(wanted) }),
  packages: () => request<InstalledPackage[]>("/packages"),
  packageContent: (id: string) => request<PackageContent>(`/packages/${encodeURIComponent(id)}/content`),
  removePackage: (id: string) => request<void>(`/packages/${encodeURIComponent(id)}`, { method: "DELETE" }),
  plugins: () => request<PluginInfo[]>("/plugins"),
  /** Liga com as permissões que o usuário viu; se o manifesto mudou nesse meio-tempo, o daemon recusa (409). */
  enablePlugin: (id: string, approval: PluginPermissions & { windows_trusted?: boolean; command: string[]; digest?: string; actions?: string[]; tools_without_preset?: boolean }) =>
    request<PluginInfo>(`/plugins/${encodeURIComponent(id)}/enable`, { method: "POST", body: JSON.stringify(approval) }),
  disablePlugin: (id: string) => request<PluginInfo>(`/plugins/${encodeURIComponent(id)}/disable`, { method: "POST" }),
  restartPlugin: (id: string) => request<PluginInfo>(`/plugins/${encodeURIComponent(id)}/restart`, { method: "POST" }),
  pluginConfig: (id: string) => request<PluginConfig>(`/plugins/${encodeURIComponent(id)}/config`),
  savePluginConfig: (id: string, values: Record<string, unknown>) =>
    request<PluginConfig>(`/plugins/${encodeURIComponent(id)}/config`, { method: "PUT", body: JSON.stringify(values) }),
  setPluginSecret: (id: string, name: string, value: string) =>
    request<PluginInfo>(`/plugins/${encodeURIComponent(id)}/secrets/${encodeURIComponent(name)}`, { method: "PUT", body: JSON.stringify({ value }) }),
  deletePluginSecret: (id: string, name: string) =>
    request<PluginInfo>(`/plugins/${encodeURIComponent(id)}/secrets/${encodeURIComponent(name)}`, { method: "DELETE" }),
  pluginSource: (id: string) => request<PluginSource>(`/plugins/${encodeURIComponent(id)}/source`),
  pluginLogs: (id: string) => request<PluginLogLine[]>(`/plugins/${encodeURIComponent(id)}/logs`),
  benchmarks: () => request<BenchmarkSnapshot>("/benchmarks"),
  saveBenchmarkSource: (provider: IntegrationProvider) =>
    request<BenchmarkSnapshot>("/benchmarks/settings", { method: "PUT", body: JSON.stringify({ provider }) }),
  saveBenchmarkKey: (key: string) =>
    request<{ key_configured: boolean }>("/benchmarks/key", {
      method: "PUT",
      body: JSON.stringify({ key }),
    }),
  deleteBenchmarkKey: () => request<void>("/benchmarks/key", { method: "DELETE" }),
  refreshBenchmarks: () => request<Job>("/benchmarks/refresh", { method: "POST" }),
  clearBenchmarkCache: () => request<void>("/benchmarks/cache", { method: "DELETE" }),
  /** O que um índice de código sabe do repositório do projeto. */
  projectCode: (id: string, refresh = false) =>
    request<ProjectCode>(`/projects/${id}/code${refresh ? "?refresh=true" : ""}`),
  /** Vincula a tarefa a um item; o título e o endereço vêm da fonte. */
  setTaskSource: (id: string, provider: IntegrationProvider, item: string) =>
    request<Task>(`/tasks/${id}/source`, { method: "PUT", body: JSON.stringify({ provider, id: item }) }),
  clearTaskSource: (id: string) => request<Task>(`/tasks/${id}/source`, { method: "DELETE" }),
  addTaskRelated: (id: string, provider: IntegrationProvider, item: string) =>
    request<Task>(`/tasks/${id}/related`, { method: "POST", body: JSON.stringify({ provider, id: item }) }),
  removeTaskRelated: (id: string, provider: IntegrationProvider, item: string) =>
    request<Task>(`/tasks/${id}/related?${new URLSearchParams({ provider, id: item })}`, { method: "DELETE" }),
  /** Conclui ou reabre, sem mudar o estado; rodando, vale quando o turno acabar. */
  closeTask: (id: string, closed: boolean) =>
    request<Task>(`/tasks/${id}/close`, { method: "POST", body: JSON.stringify({ closed }) }),
  /** Comenta na issue/work item de onde a tarefa saiu. */
  commentOnSource: (id: string, body: string) =>
    request<{ ok: boolean; url: string }>(`/tasks/${id}/source/comment`, { method: "POST", body: JSON.stringify({ body }) }),
  exportConfig: () => request<ConfigBundle>("/config/export"),
  importConfig: (bundle: unknown) =>
    request<ImportReport>("/config/import", { method: "POST", body: JSON.stringify(bundle) }),
  /** Abre a pasta da tarefa (a worktree, se houver) ou do projeto no editor do daemon (`AV_EDITOR`). */
  openTaskInEditor: (id: string) => request<{ opened: string }>(`/tasks/${id}/open-editor`, { method: "POST" }),
  openProjectInEditor: (id: string, path?: string) =>
    request<{ opened: string }>(`/projects/${id}/open-editor${path ? `?path=${encodeURIComponent(path)}` : ""}`, { method: "POST" }),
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
  discoverProjects: (path: string) =>
    request<ProjectDiscoveryResult>(`/projects/discover?${new URLSearchParams({ path })}`),
  openWorkspaceChat: (id: string, input: WorkspaceChatInput) =>
    request<Task>(`/workspaces/${id}/chats`, { method: "POST", body: JSON.stringify(input) }),
  workspaces: () => request<Workspace[]>("/workspaces"),
  saveWorkspace: (space: Partial<Workspace>) => request<Workspace>(space.id ? `/workspaces/${space.id}` : "/workspaces", {
    method: space.id ? "PUT" : "POST", body: JSON.stringify(space),
  }),
  importWorkspace: (path: string) =>
    request<WorkspaceImport>("/workspaces/import", { method: "POST", body: JSON.stringify({ path }) }),
  exportWorkspace: (id: string, path: string, overwrite: boolean) =>
    request<{ path: string }>(`/workspaces/${id}/export`, { method: "POST", body: JSON.stringify({ path, overwrite }) }),
  deleteWorkspace: (id: string) => request<void>(`/workspaces/${id}`, { method: "DELETE" }),
  workspaceSource: (id: string, source: string | null) =>
    request<void>(`/projects/${id}/workspace-source`, { method: "PUT", body: JSON.stringify(source) }),
  projects: () => request<Project[]>("/projects"),
  addProject: (path: string) =>
    request<Project>("/projects", { method: "POST", body: JSON.stringify({ path }) }),
  browseDirectories: (path?: string) =>
    request<DirListing>(`/projects/browse${path ? `?${new URLSearchParams({ path })}` : ""}`),
  updateProject: (
    id: string,
    body: { name?: string; instructions?: string; defaults?: ProjectDefaults; connections?: string[]; skills?: string[] },
  ) =>
    request<Project>(`/projects/${id}`, { method: "PUT", body: JSON.stringify(body) }),
  pauseProject: (id: string, paused: boolean) =>
    request<Project>(`/projects/${id}/pause`, { method: "POST", body: JSON.stringify({ paused }) }),
  /** A suíte que o daemon roda antes de aceitar a entrega de uma tarefa planejada; `null` desliga. Só o token mestre. */
  setProjectCheck: (id: string, check: string | null, command?: string) =>
    request<Project>(`/projects/${id}/check`, { method: "PUT", body: JSON.stringify({ check, command }) }),
  /** `files` apaga também a pasta que o agent-vision clonou; o daemon recusa se algo nela falta no remoto. */
  removeProject: (id: string, files = false) => request<void>(`/projects/${id}${files ? "?files=true" : ""}`, { method: "DELETE" }),
  /** Clona um repositório e o cadastra: o job (`projects.clone`) termina com `project_id` em `result`. */
  cloneProject: (body: { url: string; name?: string; branch?: string; into?: string; recent?: boolean }) =>
    request<Job>("/projects/clone", { method: "POST", body: JSON.stringify(body) }),
  /** Busca do remoto as novidades de um projeto clonado (`projects.fetch`, com um `PullReport` em `result`). */
  fetchProject: (id: string) => request<Job>(`/projects/${id}/fetch`, { method: "POST" }),
  projectDeliveries: (id: string) =>
    request<DeliveryGroup[]>(`/projects/${id}/deliveries?days=30&tz_offset=${-new Date().getTimezoneOffset()}`),
  projectGit: (id: string) => request<GitInfo | null>(`/projects/${id}/git`),
  /** `null` fora de um repositório. */
  projectBranches: (id: string) => request<GitBranch[] | null>(`/projects/${id}/branches`),
  repoStatus: (refresh?: boolean) =>
    request<ProjectRepoStatus[]>(`/repos/status${refresh ? "?refresh=true" : ""}`),
  projectIntegrations: (id: string) => request<IntegrationInfo[]>(`/projects/${id}/integrations`),
  planState: (id: string, signal?: AbortSignal) => request<PlanState>(`/plans/${id}`, { signal }),
  planCommand: (id: string, body: { version: string; action: string; value?: string | number }) =>
    request<PlanState>(`/plans/${id}`, { method: "POST", body: JSON.stringify(body) }),
  orchestrationProfiles: (signal?: AbortSignal) => request<OrchestrationProfile[]>("/orchestration/profiles", { signal }),
  saveOrchestrationProfile: (body: OrchestrationProfileInput) =>
    request<OrchestrationProfile>("/orchestration/profiles", { method: "POST", body: JSON.stringify(body) }),
  deleteOrchestrationProfile: (id: string) =>
    request<void>(`/orchestration/profiles/${encodeURIComponent(id)}`, { method: "DELETE" }),
  plannedWorkOverview: (signal?: AbortSignal) => request<PlannedWorkOverview>("/work", { signal }),
  plannedWork: (projectId: string, signal?: AbortSignal) =>
    request<PlannedWorkItem[]>(`/projects/${projectId}/work`, { signal }),
  /** O prompt com que o item é executado, com os rótulos no idioma pedido. */
  plannedWorkPrompt: (projectId: string, id: string, lang: "en" | "pt") =>
    request<{ prompt: string }>(`/projects/${projectId}/work/${id}/prompt?lang=${lang}`),
  createPlannedWork: (projectId: string, body: PlannedWorkFields & { kind: PlannedWorkKind }) =>
    request<PlannedWorkItem>(`/projects/${projectId}/work`, { method: "POST", body: JSON.stringify(body) }),
  updatePlannedWork: (projectId: string, id: string, body: PlannedWorkFields) =>
    request<PlannedWorkItem>(`/projects/${projectId}/work/${id}`, { method: "PUT", body: JSON.stringify(body) }),
  transitionPlannedWork: (projectId: string, id: string, body: { action: PlannedWorkAction; integrated?: boolean }) =>
    request<PlannedWorkItem>(`/projects/${projectId}/work/${id}/transition`, { method: "POST", body: JSON.stringify(body) }),
  plannedWorkPolicies: (projectId: string) =>
    request<PlannedWorkPolicy[]>(`/projects/${projectId}/work/policies`),
  savePlannedWorkPolicies: (projectId: string, policies: PlannedWorkPolicy[]) =>
    request<PlannedWorkPolicy[]>(`/projects/${projectId}/work/policies`, { method: "PUT", body: JSON.stringify(policies) }),
  /** Cria o item já vinculado ao externo, numa operação só; 409 se o externo já está vinculado a outro item. */
  importPlannedWork: (
    projectId: string,
    body: { provider: IntegrationProvider; item: string; kind: PlannedWorkKind; parent_id?: string | null; adopt?: string },
  ) => request<PlannedWorkItem>(`/projects/${projectId}/work/import`, { method: "POST", body: JSON.stringify(body) }),
  /** Colunas do board da fonte, na ordem dela; vazio quando a fonte não informa. */
  workItemColumns: (projectId: string, provider: IntegrationProvider) =>
    request<string[]>(`/projects/${projectId}/work-item-columns?provider=${encodeURIComponent(provider)}`),
  plannedWorkExternalLink: (projectId: string, id: string) =>
    request<PlannedWorkExternalLink | null>(`/projects/${projectId}/work/${id}/external`),
  linkPlannedWorkExternal: (projectId: string, id: string, body: { provider: IntegrationProvider; item: string }) =>
    request<PlannedWorkExternalLink>(`/projects/${projectId}/work/${id}/external`, { method: "PUT", body: JSON.stringify(body) }),
  unlinkPlannedWorkExternal: (projectId: string, id: string) =>
    request<void>(`/projects/${projectId}/work/${id}/external`, { method: "DELETE" }),
  syncPlannedWorkExternal: (projectId: string, id: string, direction: PlannedWorkSyncDirection) =>
    request<PlannedWorkExternalLink>(`/projects/${projectId}/work/${id}/external`, { method: "POST", body: JSON.stringify({ direction }) }),
  /** `mine` e `sprint` trocam, só nesta consulta, os filtros da configuração das integrações. */
  workItems: (
    projectId: string,
    provider: IntegrationProvider,
    q: string,
    signal?: AbortSignal,
    filters: { mine?: boolean; sprint?: boolean; refresh?: boolean } = {},
  ) => {
    const params = new URLSearchParams({ provider, q });
    for (const [key, value] of Object.entries(filters)) if (value !== undefined) params.set(key, String(value));
    return request<ListedWorkItem[]>(`/projects/${projectId}/work-items?${params}`, { signal });
  },
  workItem: (projectId: string, provider: IntegrationProvider, id: string) =>
    request<WorkItem>(`/projects/${projectId}/work-items/${encodeURIComponent(id)}?provider=${encodeURIComponent(provider)}`),
  workItemImage,
  taskRemoteImage,
  taskFileImage: (id: string, path: string, attachments = false) =>
    fileImage(`/tasks/${id}/file-image?${new URLSearchParams({ path, ...(attachments ? { attachments: "true" } : {}) })}`),
  projectFileImage: (id: string, path: string) => fileImage(`/projects/${id}/file-image?${new URLSearchParams({ path })}`),
  /** Estados para os quais o item pode ir, com o atual marcado. */
  workItemStates: (projectId: string, provider: IntegrationProvider, id: string) =>
    request<WorkItemState[]>(
      `/projects/${projectId}/work-items/${encodeURIComponent(id)}/states?provider=${encodeURIComponent(provider)}`,
    ),
  /** Muda o estado do item na origem. */
  setWorkItemState: (projectId: string, provider: IntegrationProvider, id: string, state: string) =>
    request<{ ok: boolean }>(`/projects/${projectId}/work-items/${encodeURIComponent(id)}/state`, {
      method: "POST",
      body: JSON.stringify({ provider, state }),
    }),
  /** Estado da vigia dos work items: boards, mudanças recentes e menções. */
  workWatch: () => request<WorkWatchStatus>("/work-watch"),
  /** Marca como vistas as mudanças do item, para todos os clientes. */
  markWorkItemSeen: (provider: IntegrationProvider, id: string, url: string) =>
    request<void>("/work-watch/seen", { method: "POST", body: JSON.stringify({ provider, id, url }) }),
  /** Quem atende issues, pull requests, CI...: os plugins, com o que cada um oferece. */
  providers: () => request<Provider[]>("/providers"),
  /** Confere o login e a configuração de um provedor; `config` é a da tela, ainda não salva. */
  testProvider: (provider: IntegrationProvider, config?: Record<string, unknown>) =>
    request<ConnectionTest>(`/providers/${encodeURIComponent(provider)}/test`, { method: "POST", body: JSON.stringify({ config }) }),
  machines: () => request<MachinesOverview>("/machines"),
  inviteMachine: (addr?: string) => request<MachineInvite>("/machines/invites", { method: "POST", body: JSON.stringify(addr ? { addr } : {}) }),
  removeMachine: (id: string) => request<void>(`/machines/${id}`, { method: "DELETE" }),
  /** O que dá para pedir à máquina; com ela fora do ar, o último que ela contou. */
  machineCatalog: (id: string) => request<MachineCatalog>(`/machines/${id}/catalog`),
  machineGrants: () => request<MachineGrants>("/machine-grants"),
  setMachineGrant: (project: string, grant: Omit<ProjectGrant, "project_id">) =>
    request<ProjectGrant>(`/machine-grants/${project}`, { method: "PUT", body: JSON.stringify(grant) }),
  removeMachineGrant: (project: string) => request<void>(`/machine-grants/${project}`, { method: "DELETE" }),
  remoteTasks: () => request<RemoteTask[]>("/remote-tasks"),
  /** `id` é de quem pede: repetir com o mesmo id e o mesmo corpo não cria outra tarefa. */
  createRemoteTask: (body: { id: string; machine_id: string; spec: RemoteSpec }) =>
    request<RemoteTask>("/remote-tasks", { method: "POST", body: JSON.stringify(body) }),
  /** Os eventos da cópia da conversa, com o id daqui. */
  remoteEvents: (id: string, after?: number) =>
    request<TaskEvent[]>(`/remote-tasks/${id}/events${after ? `?after=${after}` : ""}`),
  /** `id`: a referência da ação. Repetir com o mesmo não a faz duas vezes. */
  remoteAction: (id: string, body: { id: string; action: RemoteAction }) =>
    request<RemoteTask>(`/remote-tasks/${id}/actions`, { method: "POST", body: JSON.stringify(body) }),
  dropRemoteAction: (id: string, action: string) => request<RemoteTask>(`/remote-tasks/${id}/actions/${action}`, { method: "DELETE" }),
  resolveRemoteTask: (id: string, resend: boolean) =>
    request<RemoteTask>(`/remote-tasks/${id}/resolve`, { method: "POST", body: JSON.stringify({ resend }) }),
  remoteReview: (id: string) => request<RemoteReview>(`/remote-tasks/${id}/review`),
  /** `force`: apaga só a cópia daqui, sem esperar a máquina. */
  deleteRemoteTask: (id: string, force = false) => request<void>(`/remote-tasks/${id}${force ? "?force=true" : ""}`, { method: "DELETE" }),
  events: (id: string, after?: number) =>
    request<TaskEvent[]>(`/tasks/${id}/events${after != null ? `?after=${after}` : ""}`),
  /** Os últimos `n` eventos, em ordem. */
  recentEvents: (id: string, n: number) => request<TaskEvent[]>(`/tasks/${id}/events?tail=${n}`),
  previewTask: (spec: TaskSpecInput) => request<TaskPreview>("/tasks/preview", { method: "POST", body: JSON.stringify(spec) }),
  /** `attachments`: arquivos da primeira mensagem, guardados antes por `uploadPendingAttachment`. */
  submit: (spec: TaskSubmission) =>
    request<Task>("/tasks", { method: "POST", body: JSON.stringify(spec) }),
  cancel: (id: string) => request<void>(`/tasks/${id}/cancel`, { method: "POST" }),
  /** Tira a tarefa do painel de chats e a põe no quadro e nas listas. */
  promoteChat: (id: string) => request<Task>(`/tasks/${id}/promote`, { method: "POST" }),
  startNow: (id: string) => request<void>(`/tasks/${id}/start-now`, { method: "POST" }),
  retry: (id: string) => request<Task>(`/tasks/${id}/retry`, { method: "POST" }),
  /** O usuário não vai responder à pergunta #`number`: ela fecha, e o agent fica sabendo. */
  ignoreQuestion: (id: string, number: number) => request<Task>(`/tasks/${id}/questions/${number}/ignore`, { method: "POST" }),
  /** Responde a uma pergunta que o agent registrou (`question_create`): a letra de uma opção ou uma mensagem da conversa. */
  answerQuestion: (id: string, number: number, answer: { option: string } | ({ text: string } & Omit<MessageOptions, "queue">)) =>
    request<Task>(`/tasks/${id}/questions/${number}/answer`, { method: "POST", body: JSON.stringify(answer) }),
  sendMessage: (id: string, text: string, options: MessageOptions = {}) =>
    request<Task>(`/tasks/${id}/messages`, { method: "POST", body: JSON.stringify({ text, ...options }) }),
  /** O clique numa tarefa que o agent sugeriu (`suggest_task`). Devolve a tarefa da conversa. */
  resolveSuggestion: (id: string, number: number, action: SuggestionAction) =>
    request<Task>(`/tasks/${id}/suggestions/${number}`, { method: "POST", body: JSON.stringify({ action }) }),
  /** Pede que só esta conversa continue sozinha quando o limite do plano renovar (ADR 0106). */
  askLimitResume: (id: string) => request<Task>(`/tasks/${id}/limit-resume`, { method: "PUT" }),
  /** Desmarca a volta sozinha depois do limite do plano (ADR 0106). */
  cancelLimitResume: (id: string) => request<Task>(`/tasks/${id}/limit-resume`, { method: "DELETE" }),
  /** Tira uma mensagem da fila da conversa sem enviá-la. */
  unqueueMessage: (id: string, item: string) => request<Task>(`/tasks/${id}/queue/${item}`, { method: "DELETE" }),
  /**
   * "Enviar agora" (ADR 0030): parada, a tarefa recebe já; no meio de um turno, a mensagem vai para o começo da fila
   * e, na sessão viva do Claude Code, entra no turno em andamento.
   */
  sendQueuedNow: (id: string, item: string) => request<Task>(`/tasks/${id}/queue/${item}/send`, { method: "POST" }),
  /** Muda a posição de uma mensagem na fila (`to` do zero). */
  moveQueued: (id: string, item: string, to: number) =>
    request<Task>(`/tasks/${id}/queue/${item}/move`, { method: "POST", body: JSON.stringify({ to }) }),
  /**
   * Responde um pedido de permissão aberto (ADR 0028). A decisão chega depois pelo barramento
   * (`permission_decision`); `409 permission_not_open` se o pedido já foi decidido.
   */
  answerPermission: (id: string, requestId: string, answer: PermissionAnswer) =>
    request<void>(`/tasks/${id}/permissions/${encodeURIComponent(requestId)}`, { method: "POST", body: JSON.stringify(answer) }),
  /** Passa para o segundo plano o comando que segura o agent, para ele voltar a responder. */
  moveToBackground: (id: string) => request<void>(`/tasks/${id}/background`, { method: "POST" }),
  /** Encerra um comando que o Claude Code da tarefa deixou em segundo plano (ADR 0032); o fim chega pelo evento. */
  /** O comando em segundo plano e o fim da saída dele até agora. */
  backgroundCommand: (id: string, taskId: string) =>
    request<BackgroundCommand>(`/tasks/${id}/background/${encodeURIComponent(taskId)}`),
  stopBackground: (id: string, taskId: string) =>
    request<void>(`/tasks/${id}/background/${encodeURIComponent(taskId)}/stop`, { method: "POST" }),
  /** Abre o processo vivo da tarefa antes da mensagem (o usuário está digitando); não muda nada na tarefa. */
  warmTask: (id: string) => request<{ outcome: WarmOutcome }>(`/tasks/${id}/warm`, { method: "POST" }),
  // Os pedidos à sessão da CLI fora de um turno (ADR 0059). Quais valem para cada CLI: `AgentInfo.features`.
  /** Os servidores MCP que a CLI da tarefa carregou, os que não conectaram primeiro. Abre a sessão, se estiver fechada. */
  taskMcp: (id: string) => request<{ servers: McpServer[] }>(`/tasks/${id}/mcp`).then((r) => r.servers),
  /** Uma pergunta com o contexto da conversa, que não entra nela nem para o turno em andamento. */
  askAside: (id: string, text: string) =>
    request<{ answer: string }>(`/tasks/${id}/aside`, { method: "POST", body: JSON.stringify({ text }) }).then((r) => r.answer),
  rewindPreview: (id: string, seq: number) => request<RewindPreview>(`/tasks/${id}/rewind/${seq}`),
  /** Tira da conversa a mensagem `seq` e o que veio depois; devolve o texto dela. */
  rewindTask: (id: string, seq: number, files: boolean) =>
    request<{ text: string }>(`/tasks/${id}/rewind/${seq}`, { method: "POST", body: JSON.stringify({ files }) }).then((r) => r.text),
  /** Uma tarefa nova com uma cópia da conversa, aberta com `text`. */
  forkTask: (id: string, text: string) => request<Task>(`/tasks/${id}/fork`, { method: "POST", body: JSON.stringify({ text }) }),
  uploadAttachment,
  uploadPendingAttachment,
  attachmentBlob,
  uploadAvatar,
  avatarBlob,
  wsUrl: () => `${wsBase()}/ws`,
  deliveries: (id: string) => request<Delivery[]>(`/tasks/${id}/deliveries`),
  /** Solta as entregas retidas e tenta entregar de novo. */
  retryDeliveries: (id: string) => request<Delivery[]>(`/tasks/${id}/deliveries/retry`, { method: "POST" }),
  /** O que a conversa espera de tarefas que ela não delegou (ADR 0079). */
  watches: (id: string) => request<Watch[]>(`/tasks/${id}/watches`),
  /** Retira uma espera e devolve as que ficaram. */
  cancelWatch: (id: string, watch: string) => request<Watch[]>(`/tasks/${id}/watches/${watch}`, { method: "DELETE" }),
  taskReview: (id: string, scope?: "all" | "last_turn") =>
    request<TaskReview>(`/tasks/${id}/review${scope === "last_turn" ? "?scope=last_turn" : ""}`),
  /** O que os plugins acharam no diff. `refresh`: pergunta de novo a eles. */
  reviewChecks: (id: string, refresh = false) =>
    request<{ checks: ReviewCheck[] }>(`/tasks/${id}/review-checks${refresh ? "?refresh=true" : ""}`).then((reply) => reply.checks),
  /** Os comandos do agent-vision que esta conversa pode rodar. */
  chatCommands: (task: string) => request<ChatCommand[]>(`/chat-commands?task=${task}`),
  taskFiles: (id: string, path: string) =>
    request<TaskFileListing>(`/tasks/${id}/files?path=${encodeURIComponent(path)}`),
  taskFile: (id: string, path: string) =>
    request<TaskFile>(`/tasks/${id}/file?path=${encodeURIComponent(path)}`),
  saveTaskFile: (id: string, path: string, file: TaskFileSave) =>
    request<Pick<TaskFile, "revision">>(`/tasks/${id}/file?path=${encodeURIComponent(path)}`, { method: "PUT", body: JSON.stringify(file) }),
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
  /** Os comandos de barra que a CLI disse ter neste projeto, na conversa mais recente que os trouxe. */
  projectCommands: (projectId: string, agent: AgentKind) =>
    request<{ commands: CommandDetail[] }>(`/projects/${projectId}/commands?agent=${agent}`).then((reply) => reply.commands),
  /** Os pull requests abertos do repositório do projeto, os mexidos por último primeiro. */
  projectPulls: (projectId: string) => request<{ pulls: ProjectPull[] }>(`/projects/${projectId}/pulls`).then((reply) => reply.pulls),
  projectPull: (projectId: string, number: number) => request<{ pull: ProjectPull }>(`/projects/${projectId}/pulls/${number}`).then((reply) => reply.pull),
  /** O que um plugin com `context_items` oferece ao `@`. */
  contextItems: (projectId: string, provider: IntegrationProvider, q: string) =>
    request<{ items: PluginContextItem[] }>(`/projects/${projectId}/context-items?${new URLSearchParams({ provider, q })}`).then((reply) => reply.items),
  resolveContext: (projectId: string, refs: ContextRef[], taskId?: string) =>
    request<{ items: { text: string }[] }>(`/projects/${projectId}/context`, {
      method: "POST",
      body: JSON.stringify({ refs, task_id: taskId }),
    }),
  projectFileIndex: (id: string) => request<{ files: string[]; truncated: boolean }>(`/projects/${id}/file-index`),
  projectFile: (id: string, path: string) =>
    request<TaskFile>(`/projects/${id}/file?path=${encodeURIComponent(path)}`),
  saveProjectFile: (id: string, path: string, file: TaskFileSave) =>
    request<Pick<TaskFile, "revision">>(`/projects/${id}/file?path=${encodeURIComponent(path)}`, { method: "PUT", body: JSON.stringify(file) }),
  /** Sessões locais das CLIs dentro dos projetos cadastrados. */
  sessions: () => request<SessionList>("/sessions"),
  sessionStats: () => request<SessionStats[]>("/sessions/stats"),
  /** 404 quando a sessão ainda não foi indexada. */
  sessionStat: (agent: AgentKind, id: string) =>
    request<SessionStats>(`/sessions/${agent}/${encodeURIComponent(id)}/stats`),
  activeSessions: (minutes = 5) => request<ActiveSession[]>(`/sessions/active?minutes=${minutes}`),
  scanSessions: () => request<Job>("/sessions/scan", { method: "POST" }),
  /** Pastas com sessões das CLIs que ainda não são projetos (só caminho, CLIs e data), para o assistente sugerir. */
  sessionFolders: () => request<SessionFolder[]>("/sessions/folders"),
  jobs: () => request<Job[]>("/jobs"),
  /** "Configurar com IA": abre o job que devolve um rascunho de serviço (`ServiceDraft`) em `result`. */
  assistService: (projectId: string, body: {
    agent: AgentKind;
    model?: string | null;
    effort?: string | null;
    account?: string;
    current?: ServiceInput | null;
    language?: string;
  }) => request<Job>(`/projects/${projectId}/services/assist`, { method: "POST", body: JSON.stringify(body) }),
  cancelJob: (id: string) => request<Job>(`/jobs/${id}/cancel`, { method: "POST" }),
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
  searchSessions: (q: string, limit = 30, signal?: AbortSignal, project?: string) =>
    request<SessionSearchHit[]>(`/sessions/search?${new URLSearchParams({ q, limit: String(limit), ...(project ? { project } : {}) })}`, { signal }),
  mergeWorktree: (id: string) => request<Task>(`/tasks/${id}/worktree/merge`, { method: "POST" }),
  discardWorktree: (id: string) => request<Task>(`/tasks/${id}/worktree/discard`, { method: "POST" }),
  /**
   * Abre o pull request com o trabalho da worktree, ou leva para ele o que mudou (ADR 0038). Com commits de fora no branch
   * do PR, o daemon recusa com 409 `publish_warn`; `rebuild` refaz o branch. Sem texto, atualizar não muda o do PR.
   */
  publishTaskPull: (id: string, options?: { rebuild?: boolean; title?: string; body?: string }) =>
    request<Task>(`/tasks/${id}/pull`, { method: "POST", ...(options ? { body: JSON.stringify(options) } : {}) }),
  /** O título e a descrição para revisar: os que sairiam agora ou, com o PR aberto, os que estão no serviço. */
  taskPullDraft: (id: string) => request<PullDraft>(`/tasks/${id}/pull/text`),
  /** Troca o texto do PR aberto, sem publicar commits. `seen` é o que o usuário viu: se já é outro, 409. */
  editTaskPull: (id: string, change: { title?: string; body?: string; seen: { title: string; body: string } }) =>
    request<Task>(`/tasks/${id}/pull/text`, { method: "PUT", body: JSON.stringify(change) }),
  taskPullCandidates: (id: string) => request<TaskPull[]>(`/tasks/${id}/pull/candidates`),
  linkTaskPull: (id: string, reference: string) =>
    request<Task>(`/tasks/${id}/pull/link`, { method: "POST", body: JSON.stringify({ reference }) }),
  refreshTaskPull: (id: string) => request<Task>(`/tasks/${id}/pull/refresh`, { method: "POST" }),
  /** Liga um PR ou issue à conversa pelo endereço (ADR 0069). */
  addLink: (id: string, url: string) =>
    request<Task>(`/tasks/${id}/links`, { method: "PUT", body: JSON.stringify({ url, linked: true }) }),
  /** Tira um vínculo da conversa. Vai pelo que ele é: o plugin que sabe o endereço pode estar desligado. */
  removeLink: (id: string, { kind, host, owner, repo, number }: Pick<ConversationLink, "kind" | "host" | "owner" | "repo" | "number">) =>
    request<Task>(`/tasks/${id}/links`, { method: "PUT", body: JSON.stringify({ target: { kind, host, owner, repo, number }, linked: false }) }),
  refreshLinks: (id: string) => request<Task>(`/tasks/${id}/links/refresh`, { method: "POST" }),
  /** Manda ao agent, na conversa, os checks do pull request que falharam. */
  fixTaskPull: (id: string) => request<Task>(`/tasks/${id}/pull/fix`, { method: "POST" }),
  terminals: () => request<TerminalInfo[]>("/terminals"),
  openTerminal: (target: TerminalTarget & { cols: number; rows: number }) =>
    request<TerminalInfo>("/terminals", { method: "POST", body: JSON.stringify(target) }),
  /**
   * Roda `command` num shell livre em `cwd`, a começar por `terminals`, ou num novo. Devolve o terminal usado. Com `report`, o
   * resultado aparece em `taskCommands` e espera a próxima mensagem da conversa ou, com `auto`, só o fim do comando. Com
   * `hold`, ele não vai ao agent.
   */
  runInTerminal: (body: { cwd: string; command: string; terminals: string[]; cols: number; rows: number; report?: CommandReport }) =>
    request<TerminalInfo>("/terminals/run", { method: "POST", body: JSON.stringify(body) }),
  /** Os comandos executados pela conversa, com o resultado até aqui. */
  taskCommands: (id: string) => request<TaskCommand[]>(`/tasks/${id}/commands`),
  /** Decide se o agent recebe o resultado: `true` manda já, `false` segura. */
  sendTaskCommand: (id: string, command: string, send: boolean) =>
    request<void>(`/tasks/${id}/commands/${command}`, { method: "PUT", body: JSON.stringify({ send }) }),
  /** Ctrl+C num comando que ainda roda. */
  stopTaskCommand: (id: string, command: string) => request<void>(`/tasks/${id}/commands/${command}/stop`, { method: "POST" }),
  closeTerminal: (id: string) => request<void>(`/terminals/${id}/close`, { method: "POST" }),
  /** Um ditado reconhecido por um plugin. */
  speechWsUrl: () => `${wsBase()}/speech`,
  terminalWsUrl: (id: string) => `${wsBase()}/terminals/${id}/ws`,
  services: () => request<Service[]>("/services"),
  resourceUsage: () => request<ResourceUsage>("/usage"),
  createService: (projectId: string, input: ServiceInput) =>
    request<Service>(`/projects/${projectId}/services`, { method: "POST", body: JSON.stringify(input) }),
  updateService: (id: string, input: ServiceInput) =>
    request<Service>(`/services/${id}`, { method: "PUT", body: JSON.stringify(input) }),
  deleteService: (id: string) => request<void>(`/services/${id}`, { method: "DELETE" }),
  startService: (id: string) => request<Service>(`/services/${id}/start`, { method: "POST" }),
  /** Só responde depois que o processo sai (pode levar até `service_stop_secs`). */
  stopService: (id: string) => request<Service>(`/services/${id}/stop`, { method: "POST" }),
  restartService: (id: string) => request<Service>(`/services/${id}/restart`, { method: "POST" }),
  /** Roda só a preparação; termina em `exited` com o código dela. */
  prepareService: (id: string) => request<Service>(`/services/${id}/prepare`, { method: "POST" }),
  /** Log do serviço, no protocolo dos terminais; 409 se ainda não rodou desde que o daemon subiu. */
  serviceWsUrl: (id: string) => `${wsBase()}/services/${id}/ws`,
  /** Os serviços do projeto como rodam para a tarefa, na worktree dela (ADR 0037). */
  taskServices: (taskId: string) => request<TaskService[]>(`/tasks/${taskId}/services`),
  runTaskService: (taskId: string, serviceId: string, action: "start" | "stop" | "restart") =>
    request<TaskService>(`/tasks/${taskId}/services/${serviceId}/${action}`, { method: "POST" }),
  /** Sugestões dos perfis de linguagem para o projeto, menos as já cadastradas. Só sugere. */
  resourceLimits: () => request<ResourceLimitsStatus>("/resource-limits"),
  /** Não deixar o computador dormir com um agent trabalhando: a escolha e o estado de agora. */
  agentHelpers: () => request<AgentHelpers>("/agent-helpers"),
  /** Só o que veio muda. */
  saveAgentHelpers: (change: Partial<AgentHelpers>) => request<AgentHelpers>("/agent-helpers", { method: "PUT", body: JSON.stringify(change) }),
  awake: () => request<AwakeStatus>("/awake"),
  saveAwake: (settings: AwakeSettings) => request<AwakeStatus>("/awake", { method: "PUT", body: JSON.stringify(settings) }),
  /** Se saiu uma versão nova. O daemon guarda a resposta por horas; `refresh` consulta de novo. */
  update: (refresh = false) => request<UpdateStatus>(`/update${refresh ? "?refresh=true" : ""}`),
  /** O canal de atualização desta máquina. Não consulta nada de fora. */
  updateChannel: () => request<UpdateChannelInfo>("/update/channel"),
  saveUpdateChannel: (channel: UpdateChannel) =>
    request<UpdateChannelInfo>("/update/channel", { method: "PUT", body: JSON.stringify({ channel }) }),
  releases: (refresh = false) => request<ReleaseList>(`/update/releases${refresh ? "?refresh=true" : ""}`),
  /** Só os campos enviados mudam; `null` volta ao padrão. */
  /** Liga os painéis montados pelo agent para todo o sistema. */
  savePanels: (enabled: boolean) => request<{ enabled: boolean }>("/panels", { method: "PUT", body: JSON.stringify({ enabled }) }),
  /** A página isolada da prévia de um painel: fixa e sem credencial. */
  previewFrame: () => `${base()}/preview-frame`,
  /** A casca isolada de MCP Apps: fixa, origem opaca e sem credencial. */
  mcpAppFrame: () => `${base()}/mcp-app-frame`,
  /** Lê um recurso `ui://` de um plugin ou conexão MCP. */
  mcpAppResource: (kind: "plugin" | "connection", id: string, uri: string) =>
    request<{ uri: string; mimeType: string; html: string }>(
      `/mcp-apps/${kind}/${encodeURIComponent(id)}/resource?uri=${encodeURIComponent(uri)}`,
    ),
  /** Chama uma ferramenta MCP na mesma fonte (`plugin` ou `connection`) que serviu o MCP App. */
  mcpAppCall: (
    kind: "plugin" | "connection",
    id: string,
    tool: string,
    args: Record<string, unknown>,
    projectId?: string,
  ) =>
    request<Record<string, unknown>>(`/mcp-apps/${kind}/${encodeURIComponent(id)}/call`, {
      method: "POST",
      body: JSON.stringify({ tool, arguments: args, ...(projectId ? { project_id: projectId } : {}) }),
    }),
  saveSubtaskLimits: (change: Partial<Record<keyof SubtaskLimits, number | null>>) =>
    request<SubtaskLimits>("/subtask-limits", { method: "PUT", body: JSON.stringify(change) }),
  saveResourceLimits: (settings: ResourceLimits) =>
    request<ResourceLimitsStatus>("/resource-limits", { method: "PUT", body: JSON.stringify(settings) }),
  serviceSuggestions: (projectId: string) => request<ServiceSuggestion[]>(`/projects/${projectId}/services/suggestions`),
  /** Perfis de linguagem: os padrões de stack trace que o log transforma em link. */
  serviceProfiles: () => request<ProfileInfo[]>("/service-profiles"),
  /** Arquivo do projeto para um símbolo de stack trace; `null` se não achar (classe de biblioteca). */
  resolveSource: async (projectId: string, ref: { profile: string; symbol: string; file: string; cwd: string }) => {
    const query = new URLSearchParams(ref).toString();
    try {
      return await request<{ path: string }>(`/projects/${projectId}/resolve-source?${query}`);
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) return null;
      throw e;
    }
  },
  claudeAccounts: () => request<ClaudeAccounts>("/accounts/claude"),
  /** Troca as pastas das contas do Claude Code; o daemon valida e devolve as contas em uso. */
  setClaudeAccounts: (setting: ClaudeAccountsSetting) =>
    request<ClaudeAccounts>("/accounts/claude", { method: "PUT", body: JSON.stringify(setting) }),
  /** Põe (`on`) ou tira o repasse dos limites do plano no statusline da conta. */
  setClaudeStatusline: (account: string, on: boolean) =>
    request<ClaudeAccounts>(`/accounts/claude/${encodeURIComponent(account)}/statusline`, { method: on ? "POST" : "DELETE" }),
  /** Escolhe o prazo do cache de prompt da conta; `null` volta ao padrão do Claude Code. */
  setClaudeCacheTtl: (account: string, ttl: CacheTtl | null) =>
    request<ClaudeAccounts>(`/accounts/claude/${encodeURIComponent(account)}/cache-ttl`, { method: "PUT", body: JSON.stringify({ ttl }) }),
  /** O teto de autonomia da delegação pelos terminais em cada projeto, por id; `null` é desligada. */
  terminalDelegation: () => request<Record<string, Autonomy | null>>("/hub/delegation"),
  /** Muda o teto ou desliga (`null`) a delegação pelos terminais no projeto. */
  setTerminalDelegation: (project: string, autonomy: Autonomy | null) =>
    request<Record<string, Autonomy | null>>(`/hub/delegation/${project}`, { method: "PUT", body: JSON.stringify({ autonomy }) }),
  /** Os serviços que cada projeto escolheu mostrar e se as conversas dele cadastram (ADR 0082). Sem escolha, não aparece. */
  servicePrefs: () => request<Record<string, ServicePrefs>>("/hub/services"),
  setServicePrefs: (project: string, prefs: ServicePrefs) =>
    request<Record<string, ServicePrefs>>(`/hub/services/${project}`, { method: "PUT", body: JSON.stringify(prefs) }),
  /** Modelos que nenhuma tarefa nova pode pedir, por CLI (o daemon recusa no envio). */
  /** O nível padrão do assistente e o teto por hora (ADR 0039). Só o token mestre. */
  assistant: () => request<AssistantSettings>("/assistant"),
  setAssistantLevel: (level: AssistantLevel) =>
    request<AssistantSettings>("/assistant", { method: "PUT", body: JSON.stringify({ level }) }),
  /** O preset do assistente (criado na primeira vez, com a CLI e o modelo dados) e a pasta vazia da conversa. */
  openAssistant: (first: { agent?: AgentKind; model?: string | null } = {}) =>
    request<{ preset: Preset; cwd: string; settings: AssistantSettings }>("/assistant/open", { method: "POST", body: JSON.stringify(first) }),
  /** O que espera o clique do usuário em qualquer conversa: do assistente, da orquestração direta e dos bots (ADR 0109). */
  approvals: () => request<PendingApproval[]>("/approvals"),
  /** As mudanças que a conversa pediu, da mais antiga para a mais nova. */
  assistantActions: (taskId: string) => request<AssistantAction[]>(`/tasks/${taskId}/assistant/actions`),
  /** `version`: a da proposta que está na tela; se ela mudou em outra janela, aprovar é recusado. */
  decideAssistantAction: (taskId: string, actionId: string, approve: boolean, version?: number) =>
    request<AssistantAction>(`/tasks/${taskId}/assistant/actions/${actionId}`, { method: "POST", body: JSON.stringify({ approve, version }) }),
  acceptPlanItem: (taskId: string, actionId: string, itemId: string, version: number, accepted: boolean) =>
    request<AssistantAction>(`/tasks/${taskId}/assistant/actions/${actionId}/plan/${itemId}/accepted`, { method: "PUT", body: JSON.stringify({ version, accepted }) }),
  editPlanProposal: (taskId: string, actionId: string, itemId: string, edit: PlanProposalEdit) =>
    request<AssistantAction>(`/tasks/${taskId}/assistant/actions/${actionId}/plan/${itemId}`, { method: "PUT", body: JSON.stringify(edit) }),
  /** Chama o assistente de dentro da conversa (`@assistente`): ele nasce como subtarefa dela e age só no projeto dela. */
  askAssistant: (taskId: string, prompt: string) =>
    request<Task>(`/tasks/${taskId}/assistant/ask`, { method: "POST", body: JSON.stringify({ prompt }) }),
  /** O nível só desta conversa; `null` devolve ao padrão. */
  setAssistantConversationLevel: (taskId: string, level: AssistantLevel | null) =>
    request<Task>(`/tasks/${taskId}/assistant/level`, { method: "PUT", body: JSON.stringify({ level }) }),
  blockedModels: () => request<BlockedModels>("/blocked-models"),
  setBlockedModels: (blocked: BlockedModels) =>
    request<BlockedModels>("/blocked-models", { method: "PUT", body: JSON.stringify(blocked) }),
  /** O Code Mode das sessões novas do Claude Code. */
  codeMode: () => request<CodeModeSetting>("/claude-code-mode"),
  setCodeMode: (enabled: boolean) =>
    request<CodeModeSetting>("/claude-code-mode", { method: "PUT", body: JSON.stringify({ enabled }) }),
  /** Se as worktrees novas recebem os arquivos do `.worktreeinclude` do projeto. */
  worktreeInclude: () => request<WorktreeIncludeSetting>("/worktree-include"),
  setWorktreeInclude: (enabled: boolean) =>
    request<WorktreeIncludeSetting>("/worktree-include", { method: "PUT", body: JSON.stringify({ enabled }) }),
  /** Depois de quantos dias parada uma tarefa tem o detalhe das ferramentas encurtado; `null`: desligado. */
  historyRetention: () => request<HistoryRetention>("/history-retention"),
  setHistoryRetention: (days: number | null) =>
    request<HistoryRetention>("/history-retention", { method: "PUT", body: JSON.stringify({ days }) }),
  /** Encurta (ou, com `dryRun`, conta) o detalhe das tarefas paradas há mais de `days` dias. */
  shortenHistory: (days: number, dryRun: boolean) =>
    request<HistoryReport>("/history-retention/run", { method: "POST", body: JSON.stringify({ days, dry_run: dryRun }) }),
  /** Se a worktree é encerrada quando o trabalho dela entra por um pull request mesclado. */
  closeWhenMerged: () => request<CloseWhenMerged>("/close-when-merged"),
  setCloseWhenMerged: (enabled: boolean) =>
    request<CloseWhenMerged>("/close-when-merged", { method: "PUT", body: JSON.stringify({ enabled }) }),
  /** Depois de quantos dias parada uma tarefa perde o build da worktree; `null`: desligado. */
  buildCleanup: () => request<BuildCleanup>("/build-cleanup"),
  setBuildCleanup: (days: number | null) =>
    request<BuildCleanup>("/build-cleanup", { method: "PUT", body: JSON.stringify({ days }) }),
  /** Apaga (ou, com `dryRun`, conta) o build das paradas há pelo menos `days` dias; 0: todas as paradas. */
  cleanBuilds: (days: number, dryRun: boolean) =>
    request<BuildReport>("/build-cleanup/run", { method: "POST", body: JSON.stringify({ days, dry_run: dryRun }) }),
  /** O limite de compactação de cada CLI (ADR 0075); `null` herda dela. */
  compaction: () => request<CompactionSetting[]>("/compaction"),
  setCompaction: (agent: AgentKind, tokens: number | null) =>
    request<CompactionSetting[]>(`/compaction/${agent}`, { method: "PUT", body: JSON.stringify({ tokens }) }),
  modelLevels: () => request<ModelLevels>("/model-levels"),
  saveModelLevels: (levels: ModelLevels) => request<ModelLevels>("/model-levels", { method: "PUT", body: JSON.stringify(levels) }),
  preferences: () => request<Preference[]>("/preferences"),
  addPreference: (text: string) => request<Preference>("/preferences", { method: "POST", body: JSON.stringify({ text }) }),
  editPreference: (id: string, text: string) => request<Preference>(`/preferences/${id}`, { method: "PUT", body: JSON.stringify({ text }) }),
  removePreference: (id: string) => request<void>(`/preferences/${id}`, { method: "DELETE" }),
  labelRules: () => request<LabelRule[]>("/label-rules"),
  /** Troca a lista inteira de regras; o daemon valida, normaliza e devolve. */
  setLabelRules: (rules: LabelRule[]) =>
    request<LabelRule[]>("/label-rules", { method: "PUT", body: JSON.stringify(rules) }),
  // Bots (ADR 0034): tudo só com o token mestre.
  bots: () => request<Bot[]>("/bots"),
  bot: (id: string) => request<Bot>(`/bots/${id}`),
  createBot: (input: BotInput) => request<Bot>("/bots", { method: "POST", body: JSON.stringify(input) }),
  updateBot: (id: string, input: BotInput) => request<Bot>(`/bots/${id}`, { method: "PUT", body: JSON.stringify(input) }),
  deleteBot: (id: string) => request<void>(`/bots/${id}`, { method: "DELETE" }),
  botEvents: (id: string, opts: { limit?: number } = {}) => {
    const query = new URLSearchParams();
    if (opts.limit) query.set("limit", String(opts.limit));
    const qs = query.toString();
    return request<BotEvent[]>(`/bots/${id}/events${qs ? `?${qs}` : ""}`);
  },
  // Bots genéricos (ADR 0034): resumo da lista, pedido direto e execuções.
  botSummaries: () => request<BotSummary[]>("/bots/summary"),
  /** Pede ao bot: abre a tarefa da execução e a devolve. */
  runBot: (id: string, input: BotRunInput) => request<Task>(`/bots/${id}/run`, { method: "POST", body: JSON.stringify(input) }),
  /** Sem `limit`, o padrão do daemon (as mais novas primeiro). */
  botRuns: (id: string, limit?: number) => request<Task[]>(`/bots/${id}/runs${limit ? `?limit=${limit}` : ""}`),
  // Vínculos reutilizáveis; apagar um em uso é 409 `link_in_use`.
  links: () => request<LinkSummary[]>("/links"),
  createLink: (input: BotLinkInput) => request<BotLink>("/links", { method: "POST", body: JSON.stringify(input) }),
  updateLink: (id: string, input: BotLinkInput) => request<BotLink>(`/links/${id}`, { method: "PUT", body: JSON.stringify(input) }),
  deleteLink: (id: string) => request<void>(`/links/${id}`, { method: "DELETE" }),
  // Agendamentos do app (bot ou tarefa comum).
  workflows: () => request<WorkflowInfo[]>("/workflows"),
  workflow: (name: string) => request<WorkflowText>(`/workflows/${encodeURIComponent(name)}`),
  createWorkflow: (name: string, source: string) =>
    request<WorkflowText>("/workflows", { method: "POST", body: JSON.stringify({ name, source }) }),
  /** `base`: o `hash` do texto aberto; sem ele, grava por cima do que houver. */
  saveWorkflow: (name: string, source: string, base?: string) =>
    request<WorkflowText>(`/workflows/${encodeURIComponent(name)}`, { method: "PUT", body: JSON.stringify({ source, base }) }),
  deleteWorkflow: (name: string) => request<void>(`/workflows/${encodeURIComponent(name)}`, { method: "DELETE" }),
  checkWorkflow: (name: string, source: string) =>
    request<WorkflowDiagnostic[]>("/workflow-check", { method: "POST", body: JSON.stringify({ name, source }) }),
  workflowTemplates: (language: "pt" | "en") => request<WorkflowTemplate[]>(`/workflow-templates?language=${language}`),
  /** Pergunta aos plugins ligados: sobe os que estão parados. */
  workflowTools: () => request<WorkflowTools>("/workflow-tools"),
  /** `attachments`: arquivos do pedido, guardados antes por `uploadPendingAttachment`. */
  runWorkflow: (name: string, project: string, inputs: Record<string, string>, attachments: string[] = []) =>
    request<WorkflowRun>(`/workflows/${encodeURIComponent(name)}/run`, {
      method: "POST",
      body: JSON.stringify({ project, inputs, ...(attachments.length ? { attachments } : {}) }),
    }),
  workflowRuns: (query: WorkflowRunQuery = {}) => {
    const params = new URLSearchParams(Object.entries(query).flatMap(([k, v]) => (v === undefined ? [] : [[k, String(v)]])));
    return request<WorkflowRunItem[]>(`/workflow-runs?${params}`);
  },
  workflowRun: (id: string) => request<WorkflowRunDetail>(`/workflow-runs/${id}`),
  cancelWorkflowRun: (id: string) => request<WorkflowRun>(`/workflow-runs/${id}/cancel`, { method: "POST" }),
  /** Uma execução nova, que reaproveita os passos que terminaram bem. */
  resumeWorkflowRun: (id: string) => request<WorkflowRun>(`/workflow-runs/${id}/resume`, { method: "POST" }),
  /** `edited`: ao aprovar, a resposta do passo revisado como a pessoa a deixou. */
  answerWorkflow: (id: string, step: string, decision: WorkflowDecision, comment?: string, edited?: unknown) =>
    request<WorkflowRunDetail>(`/workflow-runs/${id}/answer`, { method: "POST", body: JSON.stringify({ step, decision, comment, edited }) }),
  schedules: () => request<Schedule[]>("/schedules"),
  createSchedule: (input: ScheduleInput) => request<Schedule>("/schedules", { method: "POST", body: JSON.stringify(input) }),
  updateSchedule: (id: string, input: ScheduleInput) =>
    request<Schedule>(`/schedules/${id}`, { method: "PUT", body: JSON.stringify(input) }),
  deleteSchedule: (id: string) => request<void>(`/schedules/${id}`, { method: "DELETE" }),
  /** Devolve a tarefa aberta ou, num agendamento de workflow, a execução. */
  runScheduleNow: (id: string) => request<Task | WorkflowRun>(`/schedules/${id}/run`, { method: "POST" }),
  scheduleRuns: (id: string, limit?: number) => request<Task[]>(`/schedules/${id}/runs${limit ? `?limit=${limit}` : ""}`),
  /** As execuções dos agendamentos ligados nos próximos `days` dias (a linha do tempo da Agenda). */
  scheduleAgenda: (days: number) => request<AgendaEntry[]>(`/schedules/agenda?days=${days}`),
  /** As próximas datas de uma recorrência, para a prévia do editor. */
  schedulePreview: (recurrence: Recurrence) =>
    request<string[]>("/schedules/preview", { method: "POST", body: JSON.stringify({ recurrence }) }),
};

export const AGENT_LABEL: Record<AgentKind, string> = {
  claude_code: "Claude Code",
  codex: "Codex",
  omp: "Oh My Pi",
  agy: "Antigravity",
};

/** Nome curto para espaços estreitos (filtro de sessões da barra lateral). */
export const AGENT_SHORT_LABEL: Record<AgentKind, string> = {
  claude_code: "Claude",
  codex: "Codex",
  omp: "OMP",
  agy: "Agy",
};

export function isAgentKind(value: unknown): value is AgentKind {
  return typeof value === "string" && Object.hasOwn(AGENT_LABEL, value);
}

/** Tarefas ativas nas contagens do daemon: as que ainda não acabaram. */
export const activeCount = (counts: TaskCounts | undefined) =>
  counts ? counts.queued + counts.running + counts.waiting + counts.blocked : 0;

/** Tarefas em execução nas contagens do daemon: saíram da fila e não acabaram, mesmo com a CLI fechada. */
export const ongoingCount = (counts: TaskCounts | undefined) =>
  counts ? counts.running + counts.waiting + counts.blocked : 0;

/** A CLI está fechada: dá para mandar mensagem. */
export const isIdle = (s: TaskStatus) => s !== "queued" && s !== "running";

/** O trabalho acabou (esperando subtarefas ou com entrega retida, ainda não). */
export const isSettled = (s: TaskStatus) => succeeded(s) || s === "failed" || s === "cancelled";

/** O trabalho acabou bem, mesclado ou ainda por revisar. */
export const succeeded = (s: TaskStatus) => s === "review" || s === "completed";

