// Fonte única das configurações do app: cada entrada vira uma linha na seção certa, entra na busca do
// diálogo e da paleta, e sabe dizer se está diferente do padrão e como voltar a ele.
import type { TFunction } from "i18next";
import { AGENT_LABEL, isAgentKind, type AgentKind } from "@/api";
import { timeoutLabel } from "@/lib/timeout";
import {
  SHAPES,
  ACTIVITY_INDICATORS,
  CLI_IDENTITIES,
  CODE_FONT_SIZES,
  COMMS_PENDING_DAYS,
  COST_DISPLAYS,
  FORECAST_PERIODS,
  DEFAULT_SETTINGS,
  DELEGATE_MODE_DEFAULTS,
  DENSITIES,
  EDITOR_SPLITS,
  FONT_SIZES,
  LIMIT_WARN_PERCENTS,
  LIVE_SESSION_MINUTES,
  LIVE_CARD_LINES,
  MOTIONS, TEXT_ANIMATIONS, TOOL_DIFFS, TOOL_GROUPS, TOOL_IMAGES, TRANSCRIPT_LEVELS,
  NARRATION_INTERVALS,
  NARRATION_MODES,
  NOTIFY_CHANNELS,
  RADII,
  REPO_STATUS_REFRESH_MINUTES,
  REVIEW_FAILURES,
  SESSION_ACTIVITY,
  SESSION_AGES,
  SESSION_DETAILS,
  STALL_MINUTES,
  SUMMARY_TIMES,
  TASK_TIMEOUTS,
  THEMES,
  WORK_TRAILS,
  COMMENT_ON_CLOSE,
  LANGUAGES,
  type UserSettings,
} from "@/lib/user-settings";

export const SETTINGS_SECTIONS = [
  "general",
  "appearance",
  "sidebar",
  "shortcuts",
  "notifications",
  "tasks",
  "accounts",
  "bots",
  "connections",
  "skills",
  "integrations",
  "tokens",
  "plugins",
  "maintenance",
  "system",
] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export const SECTION_GROUPS: readonly { id: string; sections: readonly SettingsSection[] }[] = [
  { id: "app", sections: ["general", "appearance", "sidebar", "shortcuts", "notifications"] },
  { id: "work", sections: ["tasks", "accounts", "bots"] },
  { id: "daemon", sections: ["connections", "skills", "integrations", "tokens", "plugins", "maintenance", "system"] },
];

type Options = (t: TFunction) => readonly (readonly [string, string])[];

type Base = {
  id: string;
  section: SettingsSection;
  /** Bloco com título dentro da seção; entradas seguidas do mesmo bloco ficam no mesmo cartão. */
  block?: string;
  /** Chaves do i18n. */
  label: string;
  description?: string;
  disabledWhen?: (s: UserSettings) => boolean;
  /** Aviso (chave do i18n) mostrado abaixo da linha quando o valor escolhido pede cuidado. */
  warning?: (s: UserSettings) => string | undefined;
  /** Fora do "restaurar padrão" (o idioma: restaurar a seção não deve trocar a língua da tela). */
  keepOnReset?: boolean;
};

type BooleanKey = { [K in keyof UserSettings]: UserSettings[K] extends boolean ? K : never }[keyof UserSettings];
type StringKey = { [K in keyof UserSettings]: UserSettings[K] extends string ? K : never }[keyof UserSettings];

export type SwitchSetting = Base & { kind: "switch"; key: BooleanKey };
export type ChoiceSetting = Base & {
  kind: "choice";
  keys: readonly (keyof UserSettings)[];
  options: Options;
  get: (s: UserSettings) => string;
  set: (value: string) => Partial<UserSettings> | null;
  /** Até 4 opções viram botões lado a lado; mais que isso, uma lista. */
  control?: "segmented" | "select";
};
/** Controle próprio (`components/settings/custom.tsx`), achado pelo `id`. */
export type CustomSetting = Base & { kind: "custom"; keys: readonly (keyof UserSettings)[]; layout: "inline" | "stacked" };
/** Bloco inteiro com estado próprio, em geral guardado no daemon: não tem padrão para restaurar. */
export type PanelSetting = Base & { kind: "panel" };

export type SettingDef = SwitchSetting | ChoiceSetting | CustomSetting | PanelSetting;

const onOff = (key: BooleanKey, base: Omit<Base, "id">): SwitchSetting => ({ ...base, id: key, kind: "switch", key });

function choice<K extends StringKey>(
  key: K,
  values: readonly UserSettings[K][],
  label: (value: UserSettings[K], t: TFunction) => string,
  base: Omit<Base, "id">,
  control?: ChoiceSetting["control"],
): ChoiceSetting {
  return {
    ...base,
    id: key,
    kind: "choice",
    keys: [key],
    control,
    options: (t) => values.map((value) => [value as string, label(value, t)] as const),
    get: (s) => s[key] as string,
    set: (value) => ((values as readonly string[]).includes(value) ? ({ [key]: value } as Partial<UserSettings>) : null),
  };
}

const minutes = (value: string, t: TFunction) => timeoutLabel(Number(value), t);
const notificationsOff = (s: UserSettings) => !s.notifications;

export const SETTINGS: readonly SettingDef[] = [
  choice("language", LANGUAGES, (v, t) => t(v === "en" ? "settings.english" : v === "pt-BR" ? "settings.portuguese" : "settings.system"), {
    section: "general", block: "language", label: "settings.language", keepOnReset: true,
  }),
  onOff("titleCounts", { section: "general", block: "window", label: "settings.titleCounts", description: "settings.titleCountsDescription" }),
  onOff("showCostToday", { section: "general", block: "window", label: "settings.showCostToday", description: "settings.showCostTodayDescription" }),
  onOff("showActivityButton", { section: "general", block: "window", label: "settings.showActivityButton", description: "settings.showActivityButtonDescription" }),
  onOff("countSubtasks", { section: "general", block: "window", label: "settings.countSubtasks", description: "settings.countSubtasksDescription" }),
  choice("reviewFailures", REVIEW_FAILURES, (v, t) => t(`settings.reviewFailures.${v}`), {
    section: "general", block: "window", label: "settings.reviewFailures", description: "settings.reviewFailuresDescription",
  }),
  onOff("helpBot", { section: "general", block: "window", label: "settings.helpBot", description: "settings.helpBotDescription" }),
  choice("costDisplay", COST_DISPLAYS, (v, t) => t(`settings.costDisplay.${v}`), {
    section: "general", block: "cost", label: "settings.costDisplay", description: "settings.costDisplayDescription",
  }),
  choice("forecastPeriod", FORECAST_PERIODS, (v, t) => t(`settings.forecastPeriod.${v}`), {
    section: "general", block: "cost", label: "settings.forecastPeriod", description: "settings.forecastPeriodDescription",
  }),
  {
    id: "forecastBudget", kind: "custom", keys: ["forecastBudgetUsd"], layout: "inline",
    section: "general", block: "cost", label: "settings.forecastBudget", description: "settings.forecastBudgetDescription",
  },
  onOff("boardTreeCost", { section: "general", block: "board", label: "settings.boardTreeCost", description: "settings.boardTreeCostDescription" }),
  onOff("boardSubtasks", { section: "general", block: "board", label: "settings.boardSubtasks", description: "settings.boardSubtasksDescription" }),
  onOff("boardSprint", { section: "general", block: "board", label: "settings.boardSprint", description: "settings.boardSprintDescription" }),
  { id: "setupWizard", kind: "panel", section: "general", label: "setup.settingsTitle", description: "setup.settingsDescription" },

  choice("theme", THEMES, (v, t) => t(v === "system" ? "settings.system" : v === "light" ? "settings.light" : "settings.dark"), {
    section: "appearance", block: "theme", label: "settings.mode",
  }),
  { id: "preset", kind: "custom", keys: ["preset"], layout: "stacked", section: "appearance", block: "theme", label: "settings.theme" },
  { id: "accent", kind: "custom", keys: ["accent"], layout: "stacked", section: "appearance", block: "theme", label: "settings.accent" },
  {
    id: "accentPlaces", kind: "custom", keys: ["accentPlaces"], layout: "stacked",
    section: "appearance", block: "theme", label: "settings.accentPlaces", description: "settings.accentPlacesDescription",
  },
  {
    id: "mainSurface", kind: "custom", keys: ["mainSurface", "mainSurfaceColor"], layout: "stacked",
    section: "appearance", block: "theme", label: "settings.mainSurface", description: "settings.mainSurfaceDescription",
  },
  choice("shape", SHAPES, (v, t) => t(`settings.shape.${v}`), {
    section: "appearance", block: "theme", label: "settings.shape", description: "settings.shapeDescription",
  }),
  {
    id: "titleFont", kind: "custom", keys: ["titleFont"], layout: "stacked",
    section: "appearance", block: "theme", label: "settings.titleFont", description: "settings.titleFontDescription",
  },
  {
    id: "figureFont", kind: "custom", keys: ["figureFont"], layout: "stacked",
    section: "appearance", block: "theme", label: "settings.figureFont", description: "settings.figureFontDescription",
  },
  {
    id: "uiFont", kind: "custom", keys: ["uiFont", "uiFontName"], layout: "stacked",
    section: "appearance", block: "text", label: "settings.uiFont", description: "settings.uiFontDescription",
  },
  {
    id: "textFont", kind: "custom", keys: ["textFont", "textFontName"], layout: "stacked",
    section: "appearance", block: "text", label: "settings.textFont", description: "settings.textFontDescription",
  },
  choice("fontSize", FONT_SIZES, (v, t) => t(v === "sm" ? "settings.small" : v === "md" ? "settings.medium" : "settings.large"), {
    section: "appearance", block: "text", label: "settings.fontSize",
  }),
  choice("density", DENSITIES, (v, t) => t(v === "comfortable" ? "settings.comfortable" : "settings.compact"), {
    section: "appearance", block: "text", label: "settings.density",
  }),
  choice("radius", RADII, (v, t) => t(v === "none" ? "settings.none" : v === "sm" ? "settings.small" : "settings.medium"), {
    section: "appearance", block: "text", label: "settings.radius",
  }),
  choice("reduceMotion", MOTIONS, (v, t) => t(v === "system" ? "settings.followSystem" : v === "always" ? "settings.always" : "settings.never"), {
    section: "appearance", block: "text", label: "settings.reduceMotion",
  }),
  choice("textAnimation", TEXT_ANIMATIONS, (v, t) => t(`settings.textAnimation.${v}`), {
    section: "appearance", block: "text", label: "settings.textAnimation", description: "settings.textAnimationDescription",
  }),
  onOff("textCaret", {
    section: "appearance", block: "text", label: "settings.textCaret", description: "settings.textCaretDescription",
    disabledWhen: (s) => s.reduceMotion === "always",
  }),
  onOff("agentFaces", { section: "appearance", block: "faces", label: "settings.agentFaces", description: "settings.agentFacesDescription" }),
  choice("cliIdentity", CLI_IDENTITIES, (v, t) => t(`settings.cliIdentity.${v}`), {
    section: "appearance", block: "faces", label: "settings.cliIdentity", description: "settings.cliIdentityDescription",
    disabledWhen: (s) => !s.agentFaces,
  }),
  onOff("faceStatusRing", {
    section: "appearance", block: "faces", label: "settings.faceStatusRing", description: "settings.faceStatusRingDescription",
    disabledWhen: (s) => !s.agentFaces,
  }),
  { id: "cliFaces", kind: "custom", keys: ["cliFaces"], layout: "stacked", section: "appearance", block: "faces", label: "settings.cliFaces", description: "settings.cliFacesDescription" },
  onOff("toolWindowStripes", { section: "appearance", block: "text", label: "settings.toolWindowStripes", description: "settings.toolWindowStripesDescription" }),
  {
    id: "codeFont", kind: "custom", keys: ["codeFont", "codeFontName"], layout: "stacked",
    section: "appearance", block: "terminal", label: "settings.codeFont", description: "settings.codeFontDescription",
  },
  choice("codeFontSize", CODE_FONT_SIZES, (v) => v, {
    section: "appearance", block: "terminal", label: "settings.codeFontSize", description: "settings.pixels",
  }, "select"),
  onOff("terminalFullBleed", { section: "appearance", block: "terminal", label: "settings.terminalFullBleed", description: "settings.terminalFullBleedDescription" }),
  {
    id: "terminalEffects", kind: "custom", keys: ["terminalEffects", "terminalShaderCode"], layout: "stacked",
    section: "appearance", block: "terminal", label: "settings.terminalEffects",
  },
  onOff("serviceLogColors", { section: "appearance", block: "services", label: "settings.serviceLogColors", description: "settings.serviceLogColorsDescription" }),
  onOff("serviceLogCompact", { section: "appearance", block: "services", label: "settings.serviceLogCompact", description: "settings.serviceLogCompactDescription" }),
  onOff("serviceUsage", { section: "appearance", block: "services", label: "settings.serviceUsage", description: "settings.serviceUsageDescription" }),

  choice("activityIndicator", ACTIVITY_INDICATORS, (v, t) => t(v === "count" ? "settings.activityCount" : "settings.activityDot"), {
    section: "sidebar", block: "sidebar", label: "settings.activityIndicator", description: "settings.activityIndicatorDescription",
  }),
  choice("sessionMaxAge", SESSION_AGES, (v, t) => (v === "0" ? t("settings.sessionMaxAge.all") : t("settings.sessionMaxAge.days", { count: Number(v) })), {
    section: "sidebar", block: "sidebar", label: "settings.sessionMaxAge", description: "settings.sessionMaxAgeDescription",
  }),
  choice("sessionDetails", SESSION_DETAILS, (v, t) => t(`settings.sessionDetails.${v}`), {
    section: "sidebar", block: "sidebar", label: "settings.sessionDetails", description: "settings.sessionDetailsDescription",
  }),
  onOff("showTaskSessions", { section: "sidebar", block: "sidebar", label: "settings.showTaskSessions", description: "settings.showTaskSessionsDescription" }),
  onOff("sidebarBacklog", { section: "sidebar", block: "sidebar", label: "settings.sidebarBacklog", description: "settings.sidebarBacklogDescription" }),
  onOff("sidebarBacklogAccepted", {
    section: "sidebar", block: "sidebar", label: "settings.sidebarBacklogAccepted", description: "settings.sidebarBacklogAcceptedDescription",
    disabledWhen: (s) => !s.sidebarBacklog,
  }),
  onOff("sidebarJobs", { section: "sidebar", block: "sidebar", label: "settings.sidebarJobs", description: "settings.sidebarJobsDescription" }),
  choice("sessionActivity", SESSION_ACTIVITY, (v, t) => t(`settings.sessionActivity.${v}`), {
    section: "sidebar", block: "sidebar", label: "settings.sessionActivity", description: "settings.sessionActivityDescription",
  }),

  onOff("keyboardShortcuts", { section: "shortcuts", block: "keys", label: "settings.keyboardShortcuts", description: "settings.keyboardShortcutsDescription" }),
  { id: "keymap", kind: "custom", keys: ["keymap"], layout: "stacked", section: "shortcuts", label: "settings.keymap" },

  onOff("notifications", { section: "notifications", block: "tasks", label: "settings.notifications", description: "settings.notificationsDescription" }),
  {
    id: "notifyEvents", kind: "custom", keys: ["notifyCompleted", "notifyFailed", "notifyCancelled", "notifyReview", "notifyApproval"], layout: "stacked",
    section: "notifications", block: "tasks", label: "settings.notifyEvents", disabledWhen: notificationsOff,
  },
  onOff("notifySubtasks", { section: "notifications", block: "tasks", label: "settings.notifySubtasks", disabledWhen: notificationsOff }),
  onOff("notifyJobs", {
    section: "notifications", block: "tasks", label: "settings.notifyJobs", description: "settings.notifyJobsDescription", disabledWhen: notificationsOff,
  }),
  onOff("notifyWorkItems", {
    section: "notifications", block: "tasks", label: "settings.notifyWorkItems", description: "settings.notifyWorkItemsDescription", disabledWhen: notificationsOff,
  }),
  choice("notifyChannel", NOTIFY_CHANNELS, (v, t) => t(`settings.notifyChannel.${v}`), {
    section: "notifications", block: "tasks", label: "settings.notifyChannel", description: "settings.notifyChannelDescription",
  }),
  onOff("notifySound", { section: "notifications", block: "tasks", label: "settings.notifySound", disabledWhen: notificationsOff }),
  {
    id: "costAlert", kind: "custom", keys: ["costAlertUsd"], layout: "inline",
    section: "notifications", block: "tasks", label: "settings.costAlert", description: "settings.costAlertDescription", disabledWhen: notificationsOff,
  },
  {
    id: "notifyPermission", kind: "custom", keys: [], layout: "inline",
    section: "notifications", block: "tasks", label: "settings.notifyPermission", description: "settings.notifyPermissionDescription",
    disabledWhen: notificationsOff,
  },
  {
    id: "notifyTest", kind: "custom", keys: [], layout: "inline",
    section: "notifications", block: "tasks", label: "settings.notifyTestRow", description: "settings.notifyTestDescription",
  },
  choice("summaryTime", SUMMARY_TIMES, (v, t) => (v === "off" ? t("settings.notificationsOff") : v), {
    section: "notifications", block: "summary", label: "settings.summaryTime", description: "settings.summaryTimeDescription",
  }, "select"),
  { id: "webhook", kind: "panel", section: "notifications", label: "webhook.title", description: "webhook.description" },

  {
    id: "agent", kind: "choice", keys: ["agent"], section: "tasks", block: "delegate", label: "settings.defaultAgent",
    options: () => Object.entries(AGENT_LABEL),
    get: (s) => s.agent,
    set: (v) => (isAgentKind(v) ? { agent: v as AgentKind } : null),
  },
  choice("autonomy", ["read_only", "edit", "full"], (v, t) => t(v === "read_only" ? "settings.readOnly" : v === "edit" ? "settings.edit" : "settings.fullAutonomy"), {
    section: "tasks", block: "delegate", label: "settings.defaultAutonomy", description: "settings.autonomyDescription",
    warning: (s) => (s.autonomy === "full" ? "delegate.autonomyHint.full" : undefined),
  }),
  {
    id: "defaultModels", kind: "custom", keys: ["defaultModels"], layout: "stacked",
    section: "tasks", block: "delegate", label: "settings.defaultModels", description: "settings.defaultModelsHint",
  },
  {
    id: "coordinatorPreset", kind: "custom", keys: ["coordinatorPreset"], layout: "inline",
    section: "tasks", block: "delegate", label: "settings.coordinatorPreset", description: "settings.coordinatorPresetDescription",
  },
  choice("delegateMode", DELEGATE_MODE_DEFAULTS, (v, t) => t(v === "none" ? "settings.delegateModeNone" : `delegate.mode.${v}`), {
    section: "tasks", block: "delegate", label: "settings.delegateMode", description: "settings.delegateModeDescription",
  }, "select"),
  onOff("delegateIsolated", { section: "tasks", block: "delegate", label: "settings.delegateIsolated", description: "settings.delegateIsolatedDescription" }),
  onOff("delegateOptionsOpen", { section: "tasks", block: "delegate", label: "settings.delegateOptionsOpen", description: "settings.delegateOptionsOpenDescription" }),
  choice("taskTimeout", TASK_TIMEOUTS, minutes, {
    section: "tasks", block: "delegate", label: "settings.taskTimeout", description: "settings.taskTimeoutDescription",
  }, "select"),
  onOff("warnDuplicatePrompt", { section: "tasks", block: "delegate", label: "settings.warnDuplicatePrompt", description: "settings.warnDuplicatePromptDescription" }),
  onOff("embeddedDaemonHint", { section: "tasks", block: "delegate", label: "settings.embeddedDaemonHint", description: "settings.embeddedDaemonHintDescription" }),
  choice("stallMinutes", STALL_MINUTES, (v, t) => (v === "0" ? t("settings.stallOff") : minutes(v, t)), {
    section: "tasks", block: "monitoring", label: "settings.stallMinutes", description: "settings.stallMinutesDescription",
  }, "select"),
  choice("liveCardLines", LIVE_CARD_LINES, (v, t) => t("settings.liveCardLinesValue", { count: Number(v) }), {
    section: "tasks", block: "monitoring", label: "settings.liveCardLines", description: "settings.liveCardLinesDescription",
  }),
  onOff("liveJobs", { section: "tasks", block: "monitoring", label: "settings.liveJobs", description: "settings.liveJobsDescription" }),
  choice("liveSessionMinutes", LIVE_SESSION_MINUTES, minutes, {
    section: "tasks", block: "monitoring", label: "settings.liveSessionMinutes", description: "settings.liveSessionMinutesDescription",
  }, "select"),
  choice("liveNarrationMode", NARRATION_MODES, (v, t) => t(`live.narrator.${v}`), {
    section: "tasks", block: "monitoring", label: "live.narrator.title", description: "live.narrator.description",
  }),
  choice("liveNarrationInterval", NARRATION_INTERVALS, (v, t) => t("live.narrator.seconds", { count: Number(v) }), {
    section: "tasks", block: "monitoring", label: "live.narrator.interval", disabledWhen: (s) => s.liveNarrationMode === "off",
  }),
  { id: "liveNarration", kind: "panel", section: "tasks", block: "monitoring", label: "live.narrator.config.title", description: "live.narrator.config.description" },
  choice("workTrail", WORK_TRAILS, (v, t) => t(`settings.workTrail.${v}`), {
    section: "tasks", block: "planning", label: "settings.workTrail", description: "settings.workTrailDescription",
  }),
  choice("commentOnClose", COMMENT_ON_CLOSE, (v, t) => t(`settings.commentOnClose.${v}`), {
    section: "tasks", block: "planning", label: "settings.commentOnClose", description: "settings.commentOnCloseDescription",
  }),
  onOff("taskItemTitle", { section: "tasks", block: "planning", label: "settings.taskItemTitle", description: "settings.taskItemTitleDescription" }),
  onOff("workOnCards", { section: "tasks", block: "planning", label: "settings.workOnCards", description: "settings.workOnCardsDescription" }),
  onOff("workInPalette", { section: "tasks", block: "planning", label: "settings.workInPalette", description: "settings.workInPaletteDescription" }),
  onOff("workInUsage", { section: "tasks", block: "planning", label: "settings.workInUsage", description: "settings.workInUsageDescription" }),
  { id: "journalSummary", kind: "panel", section: "tasks", block: "journal", label: "journal.config.title", description: "journal.config.description" },
  choice("limitWarnPercent", LIMIT_WARN_PERCENTS, (v, t) => (v === "0" ? t("settings.limitWarnOff") : t("settings.limitWarnPercent", { percent: v })), {
    section: "tasks", block: "monitoring", label: "settings.limitWarn", description: "settings.limitWarnDescription",
  }, "select"),
  choice("toolGroups", TOOL_GROUPS, (v, t) => t(`settings.toolGroups.${v}`), {
    section: "tasks", block: "editor", label: "settings.toolGroups", description: "settings.toolGroupsDescription",
  }),
  choice("toolImages", TOOL_IMAGES, (v, t) => t(`settings.toolImages.${v}`), {
    section: "tasks", block: "editor", label: "settings.toolImages", description: "settings.toolImagesDescription",
  }),
  choice("toolDiffs", TOOL_DIFFS, (v, t) => t(`settings.toolDiffs.${v}`), {
    section: "tasks", block: "editor", label: "settings.toolDiffs", description: "settings.toolDiffsDescription",
  }),
  choice("transcriptLevel", TRANSCRIPT_LEVELS, (v, t) => t(`transcript.level.${v}`), {
    section: "tasks", block: "editor", label: "settings.transcriptLevel", description: "settings.transcriptLevelDescription",
  }),
  {
    id: "openFiles", kind: "choice", keys: ["openFiles"], section: "tasks", block: "editor",
    label: "settings.openFiles", description: "settings.openFilesDescription",
    options: (t) => [["open", t("settings.openFilesOpen")], ["closed", t("settings.openFilesClosed")]],
    get: (s) => (s.openFiles ? "open" : "closed"),
    set: (v) => (v === "open" || v === "closed" ? { openFiles: v === "open" } : null),
  },
  choice("editorSplit", EDITOR_SPLITS, (v, t) => t(v === "vertical" ? "settings.editorSplitVertical" : "settings.editorSplitHorizontal"), {
    section: "tasks", block: "editor", label: "settings.editorSplit", description: "settings.editorSplitDescription",
  }),
  choice("commsPendingDays", COMMS_PENDING_DAYS, (v, t) => t("settings.commsPendingDaysValue", { count: Number(v) }), {
    section: "tasks", block: "comms", label: "settings.commsPendingDays", description: "settings.commsPendingDaysDescription",
  }),
  onOff("commsShowInferred", { section: "tasks", block: "comms", label: "settings.commsShowInferred", description: "settings.commsShowInferredDescription" }),
  { id: "labelRules", kind: "panel", section: "tasks", label: "labelRules.title", description: "labelRules.description" },

  { id: "claudeAccounts", kind: "panel", section: "accounts", label: "claudeAccounts.title", description: "claudeAccounts.description" },
  {
    id: "claudeAccount", kind: "custom", keys: ["claudeAccount"], layout: "inline",
    section: "accounts", block: "claudeDefault", label: "settings.claudeAccount", description: "settings.claudeAccountDescription",
  },

  {
    id: "repoStatusRefreshMinutes", kind: "choice", keys: ["repoStatusRefreshMinutes"], control: "select",
    section: "integrations", block: "repos", label: "settings.repoStatusRefreshMinutes", description: "settings.repoStatusRefreshMinutesDescription",
    options: (t) => REPO_STATUS_REFRESH_MINUTES.map((m) => [String(m), timeoutLabel(m, t)] as const),
    get: (s) => String(s.repoStatusRefreshMinutes),
    set: (v) => {
      const value = REPO_STATUS_REFRESH_MINUTES.find((m) => String(m) === v);
      return value === undefined ? null : { repoStatusRefreshMinutes: value };
    },
  },
  { id: "bots", kind: "panel", section: "bots", label: "docbot.settings.title", description: "docbot.settings.description" },
  { id: "connections", kind: "panel", section: "connections", label: "connections.title", description: "connections.description" },
  { id: "skills", kind: "panel", section: "skills", label: "skills.title", description: "skills.description" },
  { id: "integrations", kind: "panel", section: "integrations", label: "settings.tab.integrations", description: "integrations.description" },
  { id: "codeIndex", kind: "panel", section: "integrations", label: "codeIndexSettings.title", description: "codeIndexSettings.description" },
  onOff("workItemShortTitles", {
    section: "integrations", block: "workItems", label: "settings.workItemShortTitles", description: "settings.workItemShortTitlesDescription",
  }),
  {
    id: "workItemBlockedTags", kind: "custom", keys: ["workItemBlockedTags"], layout: "inline",
    section: "integrations", block: "workItems", label: "settings.workItemBlockedTags", description: "settings.workItemBlockedTagsDescription",
  },
  onOff("showModelBenchmarks", {
    section: "integrations", block: "benchmarks", label: "settings.showModelBenchmarks", description: "settings.showModelBenchmarksDescription",
  }),
  { id: "benchmarks", kind: "panel", section: "integrations", block: "benchmarks", label: "benchmarks.title", description: "benchmarks.description" },

  { id: "apiTokens", kind: "panel", section: "tokens", label: "apiTokens.title", description: "apiTokens.description" },

  { id: "plugins", kind: "panel", section: "plugins", label: "plugins.title", description: "plugins.description" },

  { id: "maintenance", kind: "panel", section: "maintenance", label: "settings.tab.maintenance", description: "maintenance.description" },

  { id: "system", kind: "panel", section: "system", label: "settings.tab.system", description: "settings.system.description" },
];

export function settingKeys(def: SettingDef): readonly (keyof UserSettings)[] {
  if (def.kind === "switch") return [def.key];
  if (def.kind === "panel" || def.keepOnReset) return [];
  return def.keys;
}

export function isModified(def: SettingDef, settings: UserSettings): boolean {
  return settingKeys(def).some((key) => JSON.stringify(settings[key]) !== JSON.stringify(DEFAULT_SETTINGS[key]));
}

export function resetPatch(defs: readonly SettingDef[]): Partial<UserSettings> {
  return Object.fromEntries(defs.flatMap(settingKeys).map((key) => [key, DEFAULT_SETTINGS[key]]));
}

export function choiceControl(def: ChoiceSetting, optionCount: number): "segmented" | "select" {
  return def.control ?? (optionCount <= 4 ? "segmented" : "select");
}

export function findSetting(id: string): SettingDef | undefined {
  return SETTINGS.find((def) => def.id === id);
}

export function normalizeSearch(text: string): string {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

/**
 * Cada palavra buscada precisa começar alguma palavra do rótulo, da descrição, das opções ou do nome da
 * seção. Por início de palavra, e não por trecho: "tema" não acha "Sistema".
 */
export function searchSettings(query: string, t: TFunction): SettingDef[] {
  const words = normalizeSearch(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return SETTINGS.filter((def) => {
    const text = normalizeSearch([
      t(def.label),
      def.description ? t(def.description) : "",
      t(`settings.tab.${def.section}`),
      def.kind === "choice" ? def.options(t).map(([, label]) => label).join(" ") : "",
    ].join(" "));
    const vocabulary = text.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
    return words.every((word) => vocabulary.some((term) => term.startsWith(word)));
  });
}
