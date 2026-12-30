// Fonte única das configurações do app: cada entrada vira uma linha na seção certa, entra na busca do
// diálogo e da paleta, e sabe dizer se está diferente do padrão e como voltar a ele.
import { BROWSER_SEARCHES, SEARCH_LABEL } from "@/lib/browser-address";
import type { TFunction } from "i18next";
import { AGENT_LABEL, isAgentKind, type AgentKind } from "@/api";
import { AUTONOMIES } from "@/lib/autonomy";
import { count } from "@/lib/format";
import { timeoutLabel } from "@/lib/timeout";
import {
  GLASS_LEVELS,
  SHAPES,
  ACTIVITY_INDICATORS,
  CLI_IDENTITIES,
  CODE_FONT_SIZES,
  COMMS_PENDING_DAYS,
  COST_DISPLAYS,
  DEFAULT_SETTINGS,
  DELEGATE_MODE_DEFAULTS,
  DENSITIES,
  PANES,
  PANE_GAPS,
  EDITOR_SPLITS,
  FONT_SIZES,
  LIMIT_WARN_PERCENTS,
  LIVE_SESSION_MINUTES,
  LIVE_CARD_LINES,
  COMMAND_RESULTS, COMMAND_RESULTS_WHEN, CONVERSATION_INDEX, MESSAGES_DURING_TURN, MOTIONS, SUBTASK_OPENS, TEXT_ANIMATIONS, TOOL_DIFFS, TOOL_GROUPS, MCP_APPS, TOOL_IMAGE_SIZES, TOOL_IMAGES, TRANSCRIPT_LEVELS,
  NOTIFY_CHANNELS,
  RADII,
  REPO_STATUS_REFRESH_MINUTES,
  REVIEW_FAILURES,
  SESSION_ACTIVITY,
  SESSION_AGES,
  SESSION_DETAILS,
  STARTUP_SECONDS,
  STALL_MINUTES,
  SUMMARY_TIMES,
  TASK_TIMEOUTS,
  THEMES,
  WORK_TRAILS,
  COMMENT_ON_CLOSE,
  LANGUAGES,
  type UserSettings,
} from "@/lib/user-settings";

export const SECTION_GROUPS = [
  { id: "app", sections: ["general", "appearance", "sidebar", "details", "shortcuts", "notifications"] },
  { id: "ai", sections: ["models", "autonomy", "tasks", "bots", "skills", "connections", "vault"] },
  { id: "work", sections: ["conversation", "editor", "terminal", "services", "planning", "monitoring", "comms"] },
  { id: "external", sections: ["integrations", "benchmarks", "plugins"] },
  { id: "daemon", sections: ["cost", "tokens", "maintenance", "system"] },
] as const;
export type SettingsSection = (typeof SECTION_GROUPS)[number]["sections"][number];
export const SETTINGS_SECTIONS: SettingsSection[] = SECTION_GROUPS.flatMap((group) => [...group.sections]);

type Options = (t: TFunction) => readonly (readonly [string, string])[];

type Base = {
  id: string;
  section: SettingsSection;
  /** Entradas do mesmo bloco compartilham o cartão e o atalho na lateral. */
  block?: string;
  /** Fica na página do agent: a de um só, ou a de cada um (`each`), que mostra só a parte dele. */
  agent?: AgentKind | "each";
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
  control?: "segmented" | "select" | "slider";
};
/** Controle próprio (`components/settings/custom.tsx`), achado pelo `id`. */
export type CustomSetting = Base & { kind: "custom"; keys: readonly (keyof UserSettings)[]; layout: "inline" | "stacked" };
/** Bloco inteiro com estado próprio, em geral guardado no daemon: não tem padrão para restaurar. */
export type PanelSetting = Base & { kind: "panel"; manualSave?: boolean };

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
  onOff("showActivityButton", { section: "general", block: "window", label: "settings.showActivityButton", description: "settings.showActivityButtonDescription", disabledWhen: (s) => s.toolWindowStripes }),
  onOff("countSubtasks", { section: "general", block: "window", label: "settings.countSubtasks", description: "settings.countSubtasksDescription" }),
  onOff("countChats", { section: "general", block: "window", label: "settings.countChats", description: "settings.countChatsDescription" }),
  choice("reviewFailures", REVIEW_FAILURES, (v, t) => t(`settings.reviewFailures.${v}`), {
    section: "general", block: "window", label: "settings.reviewFailures", description: "settings.reviewFailuresDescription",
  }),
  onOff("helpBot", { section: "general", block: "window", label: "settings.helpBot", description: "settings.helpBotDescription" }),
  choice("costDisplay", COST_DISPLAYS, (v, t) => t(`settings.costDisplay.${v}`), {
    section: "cost", block: "cost", label: "settings.costDisplay", description: "settings.costDisplayDescription",
  }),
  onOff("boardTreeCost", { section: "general", block: "board", label: "settings.boardTreeCost", description: "settings.boardTreeCostDescription" }),
  onOff("boardSubtasks", { section: "general", block: "board", label: "settings.boardSubtasks", description: "settings.boardSubtasksDescription" }),
  onOff("boardSprint", { section: "general", block: "board", label: "settings.boardSprint", description: "settings.boardSprintDescription" }),
  { id: "cefRenderer", kind: "panel", section: "general", label: "settings.cefRenderer", description: "settings.cefRendererDescription" },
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
    id: "titleFont", kind: "custom", keys: ["titleFont", "titleFontName"], layout: "inline",
    section: "appearance", block: "fonts", label: "settings.titleFont", description: "settings.titleFontDescription",
  },
  {
    id: "figureFont", kind: "custom", keys: ["figureFont", "figureFontName"], layout: "inline",
    section: "appearance", block: "fonts", label: "settings.figureFont", description: "settings.figureFontDescription",
  },
  {
    id: "uiFont", kind: "custom", keys: ["uiFont", "uiFontName"], layout: "inline",
    section: "appearance", block: "fonts", label: "settings.uiFont", description: "settings.uiFontDescription",
  },
  { id: "glassBackdrop", kind: "custom", keys: ["glassBackdrop"], layout: "stacked",
    section: "appearance", block: "glass", label: "glass.backdrop", description: "glass.hint" },
  ...(["glassTransparency", "glassBlur", "glassShine", "glassDepth"] as const).map(key =>
    choice(key, GLASS_LEVELS, (v, t) => t(`glass.${v}`), {
      section: "appearance", block: "glass", label: "glass." + key,
    }, "select")),
  {
    id: "textFont", kind: "custom", keys: ["textFont", "textFontName"], layout: "inline",
    section: "appearance", block: "fonts", label: "settings.textFont", description: "settings.textFontDescription",
  },
  {
    id: "codeFont", kind: "custom", keys: ["codeFont", "codeFontName"], layout: "inline",
    section: "appearance", block: "fonts", label: "settings.codeFont", description: "settings.codeFontDescription",
  },
  choice("fontSize", FONT_SIZES, (v, t) => t(v === "sm" ? "settings.small" : v === "md" ? "settings.medium" : "settings.large"), {
    section: "appearance", block: "fonts", label: "settings.fontSize",
  }),
  choice("codeFontSize", CODE_FONT_SIZES, (v) => v, {
    section: "appearance", block: "fonts", label: "settings.codeFontSize", description: "settings.pixels",
  }, "slider"),
  choice("density", DENSITIES, (v, t) => t(v === "comfortable" ? "settings.comfortable" : "settings.compact"), {
    section: "appearance", block: "text", label: "settings.density",
  }),
  choice("panes", PANES, (v, t) => t(`settings.panes.${v}`), {
    section: "appearance", block: "text", label: "settings.panes", description: "settings.panesDescription",
  }),
  choice("paneGap", PANE_GAPS, (v, t) => (v === "theme" ? t("settings.paneGap.theme") : `${v} px`), {
    section: "appearance", block: "text", label: "settings.paneGap", description: "settings.paneGapDescription",
  }),
  choice("radius", RADII, (v, t) => t(v === "none" ? "settings.none" : v === "sm" ? "settings.small" : "settings.medium"), {
    section: "appearance", block: "text", label: "settings.radius",
  }),
  choice("reduceMotion", MOTIONS, (v, t) => t(v === "system" ? "settings.followSystem" : v === "always" ? "settings.always" : "settings.never"), {
    section: "appearance", block: "motion", label: "settings.reduceMotion",
  }),
  choice("textAnimation", TEXT_ANIMATIONS, (v, t) => t(`settings.textAnimation.${v}`), {
    section: "appearance", block: "motion", label: "settings.textAnimation", description: "settings.textAnimationDescription",
  }),
  onOff("textCaret", {
    section: "appearance", block: "motion", label: "settings.textCaret", description: "settings.textCaretDescription",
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
  { id: "cliFaces", kind: "custom", keys: ["cliFaces"], layout: "stacked", section: "models", agent: "each", label: "settings.cliFaces", disabledWhen: (s) => !s.agentFaces, description: "settings.cliFacesDescription" },
  { id: "detailLayout", kind: "custom", keys: ["detailLayout", "detailWidth"], layout: "stacked",
    section: "details", block: "details", label: "details.customize" },
  choice("detailDensity", ["inherit", ...DENSITIES], (v, t) => t(v === "inherit" ? "details.inherit" : "settings." + v), {
    section: "details", block: "details", label: "details.density",
  }, "select"),
  onOff("detailsOpen", { section: "details", block: "details", label: "details.detailsOpen" }),
  onOff("detailIdentity", { section: "details", block: "details", label: "details.detailIdentity" }),
  onOff("detailModelId", { section: "details", block: "details", label: "details.detailModelId" }),
  onOff("detailFullPath", { section: "details", block: "details", label: "details.detailFullPath" }),
  onOff("detailMeter", { section: "details", block: "details", label: "details.detailMeter" }),
  onOff("detailTokens", { section: "details", block: "details", label: "details.detailTokens" }),
  onOff("detailStopped", { section: "details", block: "details", label: "details.detailStopped" }),
  onOff("detailActiveFirst", { section: "details", block: "details", label: "details.detailActiveFirst" }),
  onOff("detailExpand", { section: "details", block: "details", label: "details.detailExpand" }),
  onOff("detailRemember", { section: "details", block: "details", label: "details.detailRemember" }),
  onOff("detailMotion", { section: "details", block: "details", label: "details.detailMotion" }),
  onOff("toolWindowStripes", { section: "appearance", block: "text", label: "settings.toolWindowStripes", description: "settings.toolWindowStripesDescription" }),
  onOff("workbenchTabs", { section: "appearance", block: "text", label: "settings.workbenchTabs", description: "settings.workbenchTabsDescription" }),
  choice("commandResults", COMMAND_RESULTS, (v, t) => v === "off" ? t("settings.commandResults.off") : t("settings.commandResults.chars", { value: count(Number(v)) }), {
    section: "terminal", block: "terminal", label: "settings.commandResults", description: "settings.commandResultsDescription",
  }),
  choice("commandResultsWhen", COMMAND_RESULTS_WHEN, (v, t) => t(`settings.commandResultsWhen.${v}`), {
    section: "terminal", block: "terminal", label: "settings.commandResultsWhen", description: "settings.commandResultsWhenDescription",
  }),
  onOff("terminalFullBleed", { section: "terminal", block: "terminal", label: "settings.terminalFullBleed", description: "settings.terminalFullBleedDescription" }),
  onOff("terminalGpu", { section: "terminal", block: "terminal", label: "settings.terminalGpu", description: "settings.terminalGpuDescription" }),
  onOff("serviceLogColors", { section: "services", block: "services", label: "settings.serviceLogColors", description: "settings.serviceLogColorsDescription" }),
  onOff("serviceLogCompact", { section: "services", block: "services", label: "settings.serviceLogCompact", description: "settings.serviceLogCompactDescription" }),
  onOff("serviceUsage", { section: "services", block: "services", label: "settings.serviceUsage", description: "settings.serviceUsageDescription" }),

  choice("sidebarDensity", DENSITIES, (v, t) => t(`settings.${v}`), {
    section: "sidebar", block: "sidebar", label: "settings.sidebarDensity",
  }),
  choice("sidebarTitleLines", ["1", "2"], (v, t) => t(`settings.sidebarTitleLines.${v}`), {
    section: "sidebar", block: "sidebar", label: "settings.sidebarTitleLines",
  }),
  choice("sidebarDates", ["relative", "full", "hidden"], (v, t) => t(`settings.sidebarDates.${v}`), {
    section: "sidebar", block: "sidebar", label: "settings.sidebarDates",
  }),
  onOff("sidebarFolders", { section: "sidebar", block: "sidebar", label: "settings.sidebarFolders", description: "settings.sidebarFoldersDescription" }),
  onOff("sidebarGit", { section: "sidebar", block: "sidebar", label: "settings.sidebarGit" }),
  onOff("sidebarFilters", { section: "sidebar", block: "sidebar", label: "settings.sidebarFilters" }),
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
    id: "dnd", kind: "custom", keys: [], layout: "inline",
    section: "notifications", block: "tasks", label: "dnd.label", description: "dnd.description",
  },
  {
    id: "notifyTest", kind: "custom", keys: [], layout: "inline",
    section: "notifications", block: "tasks", label: "settings.notifyTestRow", description: "settings.notifyTestDescription",
  },
  choice("summaryTime", SUMMARY_TIMES, (v, t) => (v === "off" ? t("settings.notificationsOff") : v), {
    section: "notifications", block: "summary", label: "settings.summaryTime", description: "settings.summaryTimeDescription", disabledWhen: notificationsOff,
  }, "select"),

  {
    id: "agent", kind: "choice", keys: ["agent"], section: "models", label: "settings.defaultAgent",
    options: () => Object.entries(AGENT_LABEL),
    get: (s) => s.agent,
    set: (v) => (isAgentKind(v) ? { agent: v as AgentKind } : null),
  },
  choice("autonomy", AUTONOMIES, (v, t) => t(`delegate.autonomy.${v}`), {
    section: "autonomy", label: "settings.defaultAutonomy", description: "settings.autonomyDescription",
  }),
  {
    id: "defaultModels", kind: "custom", keys: ["defaultModels"], layout: "stacked",
    section: "models", agent: "each", label: "settings.defaultModels", description: "settings.defaultModelsHint",
  },
  { id: "modelLevels", kind: "panel", section: "models", label: "levels.title", description: "levels.description" },
  { id: "compaction", kind: "panel", section: "models", agent: "each", label: "compaction.title", description: "compaction.description" },
  { id: "codeMode", kind: "panel", section: "models", agent: "claude_code", label: "codeMode.title", description: "codeMode.description" },
  { id: "blockedModels", kind: "panel", section: "models", agent: "each", label: "blockedModels.title", description: "blockedModels.description" },
  {
    id: "coordinatorPreset", kind: "custom", keys: ["coordinatorPreset"], layout: "inline",
    section: "planning", block: "planning", label: "settings.coordinatorPreset", description: "settings.coordinatorPresetDescription",
  },
  choice("delegateMode", DELEGATE_MODE_DEFAULTS, (v, t) => t(v === "none" ? "settings.delegateModeNone" : `delegate.mode.${v}`), {
    section: "tasks", block: "delegate", label: "settings.delegateMode", description: "settings.delegateModeDescription",
  }, "select"),
  { id: "assistantLevel", kind: "panel", section: "autonomy", label: "assistant.settings.title", description: "assistant.settings.description" },
  onOff("delegateIsolated", { section: "autonomy", label: "settings.delegateIsolated", description: "settings.delegateIsolatedDescription" }),
  onOff("delegateOptionsOpen", { section: "tasks", block: "delegate", label: "settings.delegateOptionsOpen", description: "settings.delegateOptionsOpenDescription" }),
  choice("taskTimeout", TASK_TIMEOUTS, minutes, {
    section: "autonomy", label: "settings.taskTimeout", description: "settings.taskTimeoutDescription",
  }, "select"),
  onOff("warnDuplicatePrompt", { section: "tasks", block: "delegate", label: "settings.warnDuplicatePrompt", description: "settings.warnDuplicatePromptDescription" }),
  onOff("embeddedDaemonHint", { section: "tasks", block: "delegate", label: "settings.embeddedDaemonHint", description: "settings.embeddedDaemonHintDescription" }),
  choice("startupSeconds", STARTUP_SECONDS, (v, t) => v === "0" ? t("settings.stallOff") : `${v} s`, {
    section: "monitoring", block: "monitoring", label: "settings.startupSeconds", description: "settings.startupDescription",
  }, "select"),
  choice("stallMinutes", STALL_MINUTES, (v, t) => (v === "0" ? t("settings.stallOff") : minutes(v, t)), {
    section: "monitoring", block: "monitoring", label: "settings.stallMinutes", description: "settings.stallMinutesDescription",
  }, "select"),
  choice("liveCardLines", LIVE_CARD_LINES, (v, t) => t("settings.liveCardLinesValue", { count: Number(v) }), {
    section: "monitoring", block: "monitoring", label: "settings.liveCardLines", description: "settings.liveCardLinesDescription",
  }),
  onOff("liveJobs", { section: "monitoring", block: "monitoring", label: "settings.liveJobs", description: "settings.liveJobsDescription" }),
  choice("liveSessionMinutes", LIVE_SESSION_MINUTES, minutes, {
    section: "monitoring", block: "monitoring", label: "settings.liveSessionMinutes", description: "settings.liveSessionMinutesDescription",
  }, "select"),
  choice("workTrail", WORK_TRAILS, (v, t) => t(`settings.workTrail.${v}`), {
    section: "planning", block: "planning", label: "settings.workTrail", description: "settings.workTrailDescription",
  }),
  choice("commentOnClose", COMMENT_ON_CLOSE, (v, t) => t(`settings.commentOnClose.${v}`), {
    section: "planning", block: "planning", label: "settings.commentOnClose", description: "settings.commentOnCloseDescription",
  }),
  onOff("taskItemTitle", { section: "planning", block: "planning", label: "settings.taskItemTitle", description: "settings.taskItemTitleDescription" }),
  onOff("workOnCards", { section: "planning", block: "planning", label: "settings.workOnCards", description: "settings.workOnCardsDescription" }),
  onOff("workInPalette", { section: "planning", block: "planning", label: "settings.workInPalette", description: "settings.workInPaletteDescription" }),
  onOff("workInUsage", { section: "planning", block: "planning", label: "settings.workInUsage", description: "settings.workInUsageDescription" }),
  choice("limitWarnPercent", LIMIT_WARN_PERCENTS, (v, t) => (v === "0" ? t("settings.limitWarnOff") : t("settings.limitWarnPercent", { percent: v })), {
    section: "monitoring", block: "monitoring", label: "settings.limitWarn", description: "settings.limitWarnDescription",
  }, "select"),
  choice("messageDuringTurn", MESSAGES_DURING_TURN, (v, t) => t(`settings.messageDuringTurn.${v}`), {
    section: "conversation", block: "conversation", label: "settings.messageDuringTurn", description: "settings.messageDuringTurnDescription",
  }),
  { id: "agentPanels", kind: "panel", section: "conversation", label: "agentPanels.title", description: "agentPanels.description" },
  choice("toolGroups", TOOL_GROUPS, (v, t) => t(`settings.toolGroups.${v}`), {
    section: "conversation", block: "conversation", label: "settings.toolGroups", description: "settings.toolGroupsDescription",
  }),
  choice("toolImages", TOOL_IMAGES, (v, t) => t(`settings.toolImages.${v}`), {
    section: "conversation", block: "conversation", label: "settings.toolImages", description: "settings.toolImagesDescription",
  }),
  choice("toolImageSize", TOOL_IMAGE_SIZES, (v, t) => t(`settings.toolImageSize.${v}`), {
    section: "conversation", block: "conversation", label: "settings.toolImageSize", description: "settings.toolImageSizeDescription",
  }),
  choice("toolDiffs", TOOL_DIFFS, (v, t) => t(`settings.toolDiffs.${v}`), {
    section: "conversation", block: "conversation", label: "settings.toolDiffs", description: "settings.toolDiffsDescription",
  }),
  choice("conversationIndex", CONVERSATION_INDEX, (v, t) => t(`settings.conversationIndex.${v}`), {
    section: "conversation", block: "conversation", label: "settings.conversationIndex", description: "settings.conversationIndexDescription",
  }),
  onOff("planOpen", { section: "conversation", block: "conversation", label: "settings.planOpen", description: "settings.planOpenDescription" }),
  onOff("commandOutput", { section: "conversation", block: "conversation", label: "settings.commandOutput", description: "settings.commandOutputDescription" }),
  onOff("newMessagesLine", { section: "conversation", block: "conversation", label: "settings.newMessagesLine", description: "settings.newMessagesLineDescription" }),
  onOff("quoteSelection", { section: "conversation", block: "conversation", label: "settings.quoteSelection", description: "settings.quoteSelectionDescription" }),
  choice("mcpApps", MCP_APPS, (v, t) => t(`settings.mcpApps.${v}`), {
    section: "conversation", block: "conversation", label: "settings.mcpApps", description: "settings.mcpAppsDescription",
  }),
  onOff("nativeBrowser", { section: "conversation", block: "conversation", label: "settings.nativeBrowser", description: "settings.nativeBrowserDescription" }),
  onOff("browserFollow", { section: "conversation", block: "conversation", label: "settings.browserFollow", description: "settings.browserFollowDescription" }),
  onOff("browserPresence", { section: "conversation", block: "conversation", label: "settings.browserPresence", description: "settings.browserPresenceDescription" }),
  choice("browserSearch", BROWSER_SEARCHES, (v) => SEARCH_LABEL[v], {
    section: "conversation", block: "conversation", label: "settings.browserSearch", description: "settings.browserSearchDescription",
  }),
  {
    // A largura vem do arrasto da borda do painel: restaurar volta as duas.
    id: "subtaskOpen", kind: "choice", keys: ["subtaskOpen", "subtaskWidth"], section: "conversation", block: "conversation",
    label: "settings.subtaskOpen", description: "settings.subtaskOpenDescription",
    options: (t) => SUBTASK_OPENS.map((v) => [v, t(`settings.subtaskOpen.${v}`)]),
    get: (s) => s.subtaskOpen,
    set: (v) => (v === "beside" || v === "full" ? { subtaskOpen: v } : null),
  },
  choice("transcriptLevel", TRANSCRIPT_LEVELS, (v, t) => t(`transcript.level.${v}`), {
    section: "conversation", block: "conversation", label: "settings.transcriptLevel", description: "settings.transcriptLevelDescription",
  }),
  {
    id: "openFiles", kind: "choice", keys: ["openFiles"], section: "editor", block: "editor",
    label: "settings.openFiles", description: "settings.openFilesDescription",
    options: (t) => [["open", t("settings.openFilesOpen")], ["closed", t("settings.openFilesClosed")]],
    get: (s) => (s.openFiles ? "open" : "closed"),
    set: (v) => (v === "open" || v === "closed" ? { openFiles: v === "open" } : null),
  },
  choice("editorSplit", EDITOR_SPLITS, (v, t) => t(v === "vertical" ? "settings.editorSplitVertical" : "settings.editorSplitHorizontal"), {
    section: "editor", block: "editor", label: "settings.editorSplit", description: "settings.editorSplitDescription",
  }),
  choice("commsPendingDays", COMMS_PENDING_DAYS, (v, t) => t("settings.commsPendingDaysValue", { count: Number(v) }), {
    section: "comms", block: "comms", label: "settings.commsPendingDays", description: "settings.commsPendingDaysDescription",
  }),
  onOff("commsShowInferred", { section: "comms", block: "comms", label: "settings.commsShowInferred", description: "settings.commsShowInferredDescription" }),
  { id: "labelRules", kind: "panel", manualSave: true, section: "planning", label: "labelRules.title", description: "labelRules.description" },

  { id: "claudeAccounts", kind: "panel", section: "models", agent: "claude_code", label: "claudeAccounts.title", description: "claudeAccounts.description" },
  {
    id: "claudeAccount", kind: "custom", keys: ["claudeAccount"], layout: "inline",
    section: "models", agent: "claude_code", label: "settings.claudeAccount", description: "settings.claudeAccountDescription",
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
  { id: "bots", kind: "panel", section: "bots", label: "botLinks.settings.title", description: "botLinks.settings.description" },
  { id: "connections", kind: "panel", section: "connections", label: "connections.title", description: "connections.description" },
  { id: "vault", kind: "panel", section: "vault", label: "vault.title", description: "vault.description" },
  { id: "skills", kind: "panel", section: "skills", label: "skills.title", description: "skills.description" },
  { id: "integrations", kind: "panel", manualSave: true, section: "integrations", label: "settings.tab.integrations", description: "integrations.description" },
  onOff("workItemShortTitles", {
    section: "integrations", block: "workItems", label: "settings.workItemShortTitles", description: "settings.workItemShortTitlesDescription",
  }),
  {
    id: "workItemBlockedTags", kind: "custom", keys: ["workItemBlockedTags"], layout: "inline",
    section: "integrations", block: "workItems", label: "settings.workItemBlockedTags", description: "settings.workItemBlockedTagsDescription",
  },
  onOff("showModelBenchmarks", {
    section: "benchmarks", block: "benchmarks", label: "settings.showModelBenchmarks", description: "settings.showModelBenchmarksDescription",
  }),
  { id: "benchmarks", kind: "panel", section: "benchmarks", block: "benchmarks", label: "benchmarks.title", description: "benchmarks.description" },

  { id: "apiTokens", kind: "panel", section: "tokens", label: "apiTokens.title", description: "apiTokens.description" },

  { id: "plugins", kind: "panel", section: "plugins", label: "plugins.title", description: "plugins.description" },

  { id: "maintenance", kind: "panel", section: "maintenance", label: "settings.tab.maintenance", description: "maintenance.description" },

  onOff("updateCheck", { section: "system", block: "updates", label: "settings.updateCheck", description: "settings.updateCheckDescription" }),
  onOff("updateNews", { section: "system", block: "updates", label: "settings.updateNews", description: "settings.updateNewsDescription" }),
  { id: "updateChannel", kind: "custom", keys: [], layout: "inline", section: "system", block: "updates", label: "settings.updateChannel", description: "settings.updateChannelDescription" },
  { id: "updateNow", kind: "custom", keys: [], layout: "inline", section: "system", block: "updates", label: "settings.updateNow", description: "settings.updateNowDescription" },
  { id: "resourceLimits", kind: "panel", manualSave: true, section: "system", label: "resourceLimits.title", description: "resourceLimits.description" },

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

export function choiceControl(def: ChoiceSetting, optionCount: number): "segmented" | "select" | "slider" {
  return def.control ?? (optionCount <= 4 ? "segmented" : "select");
}

export function findSetting(id: string): SettingDef | undefined {
  return SETTINGS.find((def) => def.id === id);
}

/** Onde a configuração mora: a seção, ou a página do agent (a do padrão, quando cada um tem a sua). */
export function settingView(def: SettingDef, settings: UserSettings): string {
  if (!def.agent) return def.section;
  return agentView(def.agent === "each" ? settings.agent : def.agent);
}

/** A página de um agent, dentro da seção Agents. */
export const agentView = (agent: AgentKind) => `models/${agent}`;

export function normalizeSearch(text: string): string {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

const aliases: Record<string, string> = {
  fonts: "letras tipografia fontes typography typeface fonts",
  motion: "animações animação transitions animations",
  faces: "avatar avatares avatars rostos",
  theme: "cores colors colour claro escuro dark light",
  conversation: "chat conversa mensagens messages transcript",
  tasks: "delegação delegar tarefas tasks delegation",
  models: "cli agentes modelos models contas accounts",
  autonomy: "permissões segurança sandbox isolation limits",
  taskTimeout: "timeout prazo limite",
  connections: "mcp servidores servers",
  vault: "chaveiro credenciais segredos senha secret keyring",
  shortcuts: "hotkeys keybindings teclado",
  integrations: "github azure devops gh az gitlab jira issues webhook webhooks slack discord ntfy",
  benchmarks: "artificial analysis preços prices",
  monitoring: "monitoramento monitoring",
  notifications: "alertas avisos alerts",
  updateCheck: "atualizar atualização nova versão upgrade update release",
  updateNews: "changelog novidades notas versão release what's new",
  updateChannel: "canal channel beta estável stable release atualização teste preview",
  updateNow: "atualizar atualização nova versão upgrade update release",
  resourceLimits: "travando lento engasgo ram processador desempenho performance cgroup slow memory",
};

/**
 * Cada palavra buscada precisa começar alguma palavra do rótulo, da descrição, das opções ou do nome da
 * seção. Por início de palavra, e não por trecho: "tema" não acha "Sistema".
 */
export function searchSettings(query: string, t: TFunction): SettingDef[] {
  const words = searchWords(query);
  if (words.length === 0) return [];
  return SETTINGS.filter((def) => {
    const text = normalizeSearch([
      t(def.label),
      def.description ? t(def.description) : "",
      t(`settings.tab.${def.section}`),
      def.block ? t(`settings.block.${def.block}`) : "",
      def.block ? aliases[def.block] ?? "" : "",
      aliases[def.id] ?? "",
      aliases[def.section] ?? "",
      def.kind === "choice" ? def.options(t).map(([, label]) => label).join(" ") : "",
    ].join(" "));
    return matchesWords(words, text);
  });
}

/** As palavras buscadas, já normalizadas; vazio quando não há o que buscar. */
export function searchWords(query: string): string[] {
  return normalizeSearch(query).split(/\s+/).filter(Boolean);
}

/**
 * Cada palavra começa algum termo de `text` (já normalizado). Identificadores com `_` (`AV_MAX_RUNNING`)
 * valem inteiros, a partir de cada `_` (`max_running`) e partidos (`max`, `running`).
 */
export function matchesWords(words: readonly string[], text: string): boolean {
  const vocabulary = text.split(/[^\p{L}\p{N}_]+/u).filter(Boolean).flatMap((token) => {
    const parts = token.split("_").filter(Boolean);
    return [token, ...parts.map((_, i) => parts.slice(i).join("_"))];
  });
  return words.every((word) => vocabulary.some((term) => term.startsWith(word)));
}
