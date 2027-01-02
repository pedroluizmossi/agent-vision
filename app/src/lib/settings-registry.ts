// Fonte única das configurações do app: cada entrada vira uma linha na seção certa, entra na busca do
// diálogo e da paleta, e sabe dizer se está diferente do padrão e como voltar a ele.
import { BROWSER_LINKS, BROWSER_SEARCHES, BROWSER_TABS, SEARCH_LABEL } from "@/lib/browser-address";
import type { TFunction } from "i18next";
import { AGENT_LABEL, isAgentKind, type AgentKind } from "@/api";
import { AUTONOMIES } from "@/lib/autonomy";
import { count } from "@/lib/format";
import i18n from "@/lib/i18n";
import { DEFAULT_SKIN, skinChoices } from "@/lib/skins";
import { timeoutLabel } from "@/lib/timeout";
import {
  GLASS_LEVELS,
  SHAPES,
  ACTIVITY_INDICATORS,
  CLI_IDENTITIES,
  CLOSE_DAEMONS,
  CODE_FONT_SIZES,
  COMMS_PENDING_DAYS,
  COST_DISPLAYS,
  DEFAULT_SETTINGS,
  DELEGATE_MODE_DEFAULTS,
  DENSITIES,
  PANES,
  TAB_GROUP_ACTIVES,
  TAB_GROUP_LINES,
  TAB_GROUP_STYLES,
  PANE_GAPS,
  EDITOR_SPLITS,
  FONT_SIZES,
  LIMIT_WARN_PERCENTS,
  LIVE_SESSION_MINUTES,
  COMMAND_RESULTS, COMMAND_RESULTS_WHEN, COMPANION_EVERY, CONVERSATION_INDEX, MESSAGES_DURING_TURN, MOTIONS, SUBTASK_OPENS, TEXT_ANIMATIONS, TOOL_DIFFS, TOOL_GROUPS, MCP_APPS, TOOL_IMAGE_SIZES, TOOL_IMAGES, TRANSCRIPT_LEVELS,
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

export const SETTINGS_AREAS = [
  { id: "models", topics: [] },
  { id: "conversation", topics: ["messages", "voice", "output", "helpers", "details"] },
  { id: "work", topics: ["delegate", "planning", "monitoring", "bots"] },
  { id: "tools", topics: ["terminal", "editor", "services", "browser"] },
  { id: "appearance", topics: ["theme", "fonts", "layout", "sidebar"] },
  { id: "general", topics: ["general", "notifications", "shortcuts"] },
  { id: "extensions", topics: ["plugins", "connections", "skills", "providers", "benchmarks", "store"] },
  { id: "security", topics: ["vault", "tokens", "assistant"] },
  { id: "system", topics: ["diagnostics", "updates", "limits", "maintenance"] },
] as const;

export type SettingsSection = (typeof SETTINGS_AREAS)[number]["id"];
export type SettingsTopic = (typeof SETTINGS_AREAS)[number]["topics"][number];
export const SETTINGS_SECTIONS: SettingsSection[] = SETTINGS_AREAS.map((area) => area.id);

/** Os blocos de todas as páginas. Cada um tem rótulo (`settings.block.*`) e ícone (`BLOCK_ICON`). */
export type SettingsBlock =
  | "write" | "read" | "dictation" | "toolCalls" | "media" | "agentHelp" | "mascots" | "panelBehavior" | "panelContent"
  | "delegate" | "delegateWindow" | "everyAgent" | "board" | "planItems" | "workPlaces" | "labels" | "taskHealth" | "live" | "comms"
  | "terminal" | "editor" | "services" | "browser"
  | "theme" | "codeTheme" | "chartTheme" | "glass" | "fonts" | "spacing" | "tabBars" | "motion" | "faces" | "sidebarLook" | "sidebarContent" | "sessions"
  | "language" | "window" | "header" | "counts" | "computer" | "notifyWhen" | "notifyHow" | "summary" | "keys"
  | "repos" | "integrations" | "workItems" | "benchmarks" | "store"
  | "updates" | "resources" | "subtasks" | "cost" | "maintenance";

/** Região da interface destacada pelo mini-mapa ao passar o mouse ou focar a opção. */
export type SettingImpact =
  | "titlebar"
  | "header"
  | "stripes"
  | "sidebar"
  | "conversation"
  | "convIndex"
  | "subtask"
  | "details"
  | "board"
  | "editor"
  | "terminal";

type Options = (t: TFunction) => readonly (readonly [string, string])[];

type Base = {
  id: string;
  section: SettingsSection;
  /** Tópico (subpágina) dentro da área. Ausente só nas entradas da visão geral de CLIs ou de um agent. */
  topic?: SettingsTopic;
  /** Entradas do mesmo bloco ficam juntas na página, na ordem da primeira no registro. */
  block?: SettingsBlock;
  /** Fica na página do agent: a de um só, ou a de cada um (`each`), que mostra só a parte dele. */
  agent?: AgentKind | "each";
  /** Região do app destacada no mini-mapa de impacto. */
  impact?: SettingImpact;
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
  // general/general
  choice("language", LANGUAGES, (v, t) => t(v === "en" ? "settings.english" : v === "pt-BR" ? "settings.portuguese" : "settings.system"), {
    section: "general", topic: "general", block: "language", label: "settings.language", keepOnReset: true,
  }),
  choice("closeDaemon", CLOSE_DAEMONS, (v, t) => t(`settings.closeDaemon.${v}`), {
    section: "general", topic: "general", block: "window", label: "settings.closeDaemon", description: "settings.closeDaemonDescription",
  }),
  onOff("closeToTray", { section: "general", topic: "general", block: "window", impact: "titlebar", label: "settings.closeToTray", description: "settings.closeToTrayDescription" }),
  onOff("showCostToday", { section: "general", topic: "general", block: "header", impact: "header", label: "settings.showCostToday", description: "settings.showCostTodayDescription" }),
  onOff("showActivityButton", { section: "general", topic: "general", block: "header", impact: "header", label: "settings.showActivityButton", description: "settings.showActivityButtonDescription", disabledWhen: (s) => s.toolWindowStripes }),
  onOff("helpBot", { section: "general", topic: "general", block: "header", impact: "header", label: "settings.helpBot", description: "settings.helpBotDescription" }),
  onOff("titleCounts", { section: "general", topic: "general", block: "counts", impact: "titlebar", label: "settings.titleCounts", description: "settings.titleCountsDescription" }),
  onOff("countSubtasks", { section: "general", topic: "general", block: "counts", impact: "header", label: "settings.countSubtasks", description: "settings.countSubtasksDescription" }),
  onOff("countChats", { section: "general", topic: "general", block: "counts", impact: "board", label: "settings.countChats", description: "settings.countChatsDescription" }),
  choice("reviewFailures", REVIEW_FAILURES, (v, t) => t(`settings.reviewFailures.${v}`), {
    section: "general", topic: "general", block: "counts", impact: "header", label: "settings.reviewFailures", description: "settings.reviewFailuresDescription",
  }),
  { id: "awake", kind: "panel", section: "general", topic: "general", block: "computer", label: "awake.title", description: "awake.description" },
  { id: "cefRenderer", kind: "panel", section: "general", topic: "general", block: "computer", label: "settings.cefRenderer", description: "settings.cefRendererDescription" },
  { id: "setupWizard", kind: "panel", section: "general", topic: "general", block: "computer", label: "setup.settingsTitle", description: "setup.settingsDescription" },

  choice("theme", THEMES, (v, t) => t(v === "system" ? "settings.system" : v === "light" ? "settings.light" : "settings.dark"), {
    section: "appearance", topic: "theme", block: "theme", label: "settings.mode",
  }),
  { id: "preset", kind: "custom", keys: ["preset"], layout: "stacked", section: "appearance", topic: "theme", block: "theme", label: "settings.theme" },
  { id: "accent", kind: "custom", keys: ["accent"], layout: "stacked", section: "appearance", topic: "theme", block: "theme", label: "settings.accent" },
  {
    id: "accentPlaces", kind: "custom", keys: ["accentPlaces"], layout: "stacked",
    section: "appearance", topic: "theme", block: "theme", label: "settings.accentPlaces", description: "settings.accentPlacesDescription",
  },
  {
    id: "mainSurface", kind: "custom", keys: ["mainSurface", "mainSurfaceColor"], layout: "stacked",
    section: "appearance", topic: "theme", block: "theme", label: "settings.mainSurface", description: "settings.mainSurfaceDescription",
  },
  choice("shape", SHAPES, (v, t) => t(`settings.shape.${v}`), {
    section: "appearance", topic: "theme", block: "theme", label: "settings.shape", description: "settings.shapeDescription",
  }),
  {
    id: "appIcon", kind: "custom", keys: ["appIcon"], layout: "stacked", impact: "header",
    section: "appearance", topic: "theme", block: "theme", label: "settings.appIcon", description: "settings.appIconDescription",
  },
  { id: "codeColors", kind: "custom", keys: ["codeColors"], layout: "inline", section: "appearance", topic: "theme", block: "codeTheme", label: "settings.codeColors", description: "settings.codeColorsDescription" },
  { id: "terminalColors", kind: "custom", keys: ["terminalColors"], layout: "inline", section: "appearance", topic: "theme", block: "codeTheme", label: "settings.terminalColors", description: "settings.terminalColorsDescription" },
  { id: "chartColors", kind: "custom", keys: ["chartColors"], layout: "inline", section: "appearance", topic: "theme", block: "chartTheme", label: "settings.chartColors", description: "settings.chartColorsDescription" },
  { id: "glassBackdrop", kind: "custom", keys: ["glassBackdrop"], layout: "stacked",
    section: "appearance", topic: "theme", block: "glass", label: "glass.backdrop", description: "glass.hint" },
  ...(["glassTransparency", "glassBlur", "glassShine", "glassDepth"] as const).map(key =>
    choice(key, GLASS_LEVELS, (v, t) => t(`glass.${v}`), {
      section: "appearance", topic: "theme", block: "glass", label: "glass." + key,
    }, "select")),

  {
    id: "titleFont", kind: "custom", keys: ["titleFont", "titleFontName"], layout: "inline",
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.titleFont", description: "settings.titleFontDescription",
  },
  {
    id: "figureFont", kind: "custom", keys: ["figureFont", "figureFontName"], layout: "inline",
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.figureFont", description: "settings.figureFontDescription",
  },
  {
    id: "uiFont", kind: "custom", keys: ["uiFont", "uiFontName"], layout: "inline",
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.uiFont", description: "settings.uiFontDescription",
  },
  {
    id: "textFont", kind: "custom", keys: ["textFont", "textFontName"], layout: "inline",
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.textFont", description: "settings.textFontDescription",
  },
  {
    id: "codeFont", kind: "custom", keys: ["codeFont", "codeFontName"], layout: "inline",
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.codeFont", description: "settings.codeFontDescription",
  },
  choice("fontSize", FONT_SIZES, (v, t) => t(v === "sm" ? "settings.small" : v === "md" ? "settings.medium" : "settings.large"), {
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.fontSize",
  }),
  choice("codeFontSize", CODE_FONT_SIZES, (v) => v, {
    section: "appearance", topic: "fonts", block: "fonts", label: "settings.codeFontSize", description: "settings.pixels",
  }, "slider"),

  // appearance/layout
  choice("density", DENSITIES, (v, t) => t(v === "comfortable" ? "settings.comfortable" : "settings.compact"), {
    section: "appearance", topic: "layout", block: "spacing", impact: "conversation", label: "settings.density",
  }),
  choice("panes", PANES, (v, t) => t(`settings.panes.${v}`), {
    section: "appearance", topic: "layout", block: "spacing", impact: "conversation", label: "settings.panes", description: "settings.panesDescription",
  }),
  choice("paneGap", PANE_GAPS, (v, t) => (v === "theme" ? t("settings.paneGap.theme") : `${v} px`), {
    section: "appearance", topic: "layout", block: "spacing", impact: "conversation", label: "settings.paneGap", description: "settings.paneGapDescription",
  }),
  choice("radius", RADII, (v, t) => t(v === "none" ? "settings.none" : v === "sm" ? "settings.small" : "settings.medium"), {
    section: "appearance", topic: "layout", block: "spacing", impact: "conversation", label: "settings.radius",
  }),
  onOff("toolWindowStripes", { section: "appearance", topic: "layout", block: "tabBars", impact: "stripes", label: "settings.toolWindowStripes", description: "settings.toolWindowStripesDescription" }),
  onOff("workbenchTabs", { section: "appearance", topic: "layout", block: "tabBars", impact: "header", label: "settings.workbenchTabs", description: "settings.workbenchTabsDescription" }),
  choice("tabGroupStyle", TAB_GROUP_STYLES, (v, t) => t(`settings.tabGroupStyle.${v}`), {
    section: "appearance", topic: "layout", block: "tabBars", impact: "header", label: "settings.tabGroupStyle", description: "settings.tabGroupStyleDescription",
    disabledWhen: (s) => !s.workbenchTabs,
  }),
  choice("tabGroupLine", TAB_GROUP_LINES, (v, t) => t(`settings.tabGroupLine.${v}`), {
    section: "appearance", topic: "layout", block: "tabBars", impact: "header", label: "settings.tabGroupLine", description: "settings.tabGroupLineDescription",
    disabledWhen: (s) => !s.workbenchTabs || s.tabGroupStyle !== "line",
  }),
  choice("tabGroupActive", TAB_GROUP_ACTIVES, (v, t) => t(`settings.tabGroupActive.${v}`), {
    section: "appearance", topic: "layout", block: "tabBars", impact: "header", label: "settings.tabGroupActive", description: "settings.tabGroupActiveDescription",
    disabledWhen: (s) => !s.workbenchTabs,
  }),
  choice("reduceMotion", MOTIONS, (v, t) => t(v === "system" ? "settings.followSystem" : v === "always" ? "settings.always" : "settings.never"), {
    section: "appearance", topic: "layout", block: "motion", impact: "conversation", label: "settings.reduceMotion",
  }),
  choice("textAnimation", TEXT_ANIMATIONS, (v, t) => t(`settings.textAnimation.${v}`), {
    section: "appearance", topic: "layout", block: "motion", impact: "conversation", label: "settings.textAnimation", description: "settings.textAnimationDescription",
  }),
  onOff("textCaret", {
    section: "appearance", topic: "layout", block: "motion", impact: "conversation", label: "settings.textCaret", description: "settings.textCaretDescription",
    disabledWhen: (s) => s.reduceMotion === "always",
  }),
  onOff("agentFaces", { section: "appearance", topic: "layout", block: "faces", impact: "conversation", label: "settings.agentFaces", description: "settings.agentFacesDescription" }),
  choice("cliIdentity", CLI_IDENTITIES, (v, t) => t(`settings.cliIdentity.${v}`), {
    section: "appearance", topic: "layout", block: "faces", impact: "conversation", label: "settings.cliIdentity", description: "settings.cliIdentityDescription",
    disabledWhen: (s) => !s.agentFaces,
  }),
  onOff("faceStatusRing", {
    section: "appearance", topic: "layout", block: "faces", impact: "conversation", label: "settings.faceStatusRing", description: "settings.faceStatusRingDescription",
    disabledWhen: (s) => !s.agentFaces,
  }),

  { id: "cliFaces", kind: "custom", keys: ["cliFaces"], layout: "stacked", section: "models", agent: "each", label: "settings.cliFaces", disabledWhen: (s) => !s.agentFaces, description: "settings.cliFacesDescription" },

  // conversation/details
  { id: "detailLayout", kind: "custom", keys: ["detailLayout", "detailWidth"], layout: "stacked",
    section: "conversation", topic: "details", block: "panelBehavior", impact: "details", label: "details.customize" },
  choice("detailDensity", ["inherit", ...DENSITIES], (v, t) => t(v === "inherit" ? "details.inherit" : "settings." + v), {
    section: "conversation", topic: "details", block: "panelBehavior", impact: "details", label: "details.density",
  }, "select"),
  onOff("detailsOpen", { section: "conversation", topic: "details", block: "panelBehavior", impact: "details", label: "details.detailsOpen" }),
  onOff("detailExpand", { section: "conversation", topic: "details", block: "panelBehavior", impact: "details", label: "details.detailExpand" }),
  onOff("detailRemember", { section: "conversation", topic: "details", block: "panelBehavior", impact: "details", label: "details.detailRemember" }),
  onOff("detailMotion", { section: "conversation", topic: "details", block: "panelBehavior", impact: "details", label: "details.detailMotion" }),
  onOff("detailIdentity", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailIdentity" }),
  onOff("detailModelId", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailModelId" }),
  onOff("detailFullPath", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailFullPath" }),
  onOff("detailMeter", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailMeter" }),
  onOff("detailTokens", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailTokens" }),
  onOff("detailStopped", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailStopped" }),
  onOff("detailActiveFirst", { section: "conversation", topic: "details", block: "panelContent", impact: "details", label: "details.detailActiveFirst" }),

  choice("commandResults", COMMAND_RESULTS, (v, t) => v === "off" ? t("settings.commandResults.off") : t("settings.commandResults.chars", { value: count(Number(v)) }), {
    section: "tools", topic: "terminal", block: "terminal", impact: "terminal", label: "settings.commandResults", description: "settings.commandResultsDescription",
  }),
  choice("commandResultsWhen", COMMAND_RESULTS_WHEN, (v, t) => t(`settings.commandResultsWhen.${v}`), {
    section: "tools", topic: "terminal", block: "terminal", impact: "terminal", label: "settings.commandResultsWhen", description: "settings.commandResultsWhenDescription",
  }),
  onOff("openTerminalOnRun", { section: "tools", topic: "terminal", block: "terminal", impact: "terminal", label: "settings.openTerminalOnRun", description: "settings.openTerminalOnRunDescription" }),
  onOff("terminalFullBleed", { section: "tools", topic: "terminal", block: "terminal", impact: "terminal", label: "settings.terminalFullBleed", description: "settings.terminalFullBleedDescription" }),
  onOff("terminalGpu", { section: "tools", topic: "terminal", block: "terminal", impact: "terminal", label: "settings.terminalGpu", description: "settings.terminalGpuDescription" }),

  onOff("serviceLogColors", { section: "tools", topic: "services", block: "services", label: "settings.serviceLogColors", description: "settings.serviceLogColorsDescription" }),
  onOff("serviceLogCompact", { section: "tools", topic: "services", block: "services", label: "settings.serviceLogCompact", description: "settings.serviceLogCompactDescription" }),
  onOff("serviceUsage", { section: "tools", topic: "services", block: "services", label: "settings.serviceUsage", description: "settings.serviceUsageDescription" }),

  // appearance/sidebar
  choice("sidebarDensity", DENSITIES, (v, t) => t(`settings.${v}`), {
    section: "appearance", topic: "sidebar", block: "sidebarLook", impact: "sidebar", label: "settings.sidebarDensity",
  }),
  choice("sidebarTitleLines", ["1", "2"], (v, t) => t(`settings.sidebarTitleLines.${v}`), {
    section: "appearance", topic: "sidebar", block: "sidebarLook", impact: "sidebar", label: "settings.sidebarTitleLines",
  }),
  choice("sidebarDates", ["relative", "full", "hidden"], (v, t) => t(`settings.sidebarDates.${v}`), {
    section: "appearance", topic: "sidebar", block: "sidebarLook", impact: "sidebar", label: "settings.sidebarDates",
  }),
  choice("activityIndicator", ACTIVITY_INDICATORS, (v, t) => t(v === "count" ? "settings.activityCount" : "settings.activityDot"), {
    section: "appearance", topic: "sidebar", block: "sidebarLook", impact: "sidebar", label: "settings.activityIndicator", description: "settings.activityIndicatorDescription",
  }),
  onOff("sidebarFolders", { section: "appearance", topic: "sidebar", block: "sidebarContent", impact: "sidebar", label: "settings.sidebarFolders", description: "settings.sidebarFoldersDescription" }),
  onOff("sidebarGit", { section: "appearance", topic: "sidebar", block: "sidebarContent", impact: "sidebar", label: "settings.sidebarGit" }),
  onOff("sidebarFilters", { section: "appearance", topic: "sidebar", block: "sidebarContent", impact: "sidebar", label: "settings.sidebarFilters" }),
  onOff("sidebarBacklog", { section: "appearance", topic: "sidebar", block: "sidebarContent", impact: "sidebar", label: "settings.sidebarBacklog", description: "settings.sidebarBacklogDescription" }),
  onOff("sidebarBacklogAccepted", {
    section: "appearance", topic: "sidebar", block: "sidebarContent", impact: "sidebar", label: "settings.sidebarBacklogAccepted", description: "settings.sidebarBacklogAcceptedDescription",
    disabledWhen: (s) => !s.sidebarBacklog,
  }),
  onOff("sidebarJobs", { section: "appearance", topic: "sidebar", block: "sidebarContent", impact: "sidebar", label: "settings.sidebarJobs", description: "settings.sidebarJobsDescription" }),
  choice("sessionMaxAge", SESSION_AGES, (v, t) => (v === "0" ? t("settings.sessionMaxAge.all") : t("settings.sessionMaxAge.days", { count: Number(v) })), {
    section: "appearance", topic: "sidebar", block: "sessions", impact: "sidebar", label: "settings.sessionMaxAge", description: "settings.sessionMaxAgeDescription",
  }),
  choice("sessionDetails", SESSION_DETAILS, (v, t) => t(`settings.sessionDetails.${v}`), {
    section: "appearance", topic: "sidebar", block: "sessions", impact: "sidebar", label: "settings.sessionDetails", description: "settings.sessionDetailsDescription",
  }),
  onOff("showTaskSessions", { section: "appearance", topic: "sidebar", block: "sessions", impact: "sidebar", label: "settings.showTaskSessions", description: "settings.showTaskSessionsDescription" }),
  choice("sessionActivity", SESSION_ACTIVITY, (v, t) => t(`settings.sessionActivity.${v}`), {
    section: "appearance", topic: "sidebar", block: "sessions", impact: "sidebar", label: "settings.sessionActivity", description: "settings.sessionActivityDescription",
  }),

  onOff("keyboardShortcuts", { section: "general", topic: "shortcuts", block: "keys", label: "settings.keyboardShortcuts", description: "settings.keyboardShortcutsDescription" }),
  { id: "keymap", kind: "custom", keys: ["keymap"], layout: "stacked", section: "general", topic: "shortcuts", block: "keys", label: "settings.keymap" },

  // general/notifications
  onOff("notifications", { section: "general", topic: "notifications", block: "notifyWhen", label: "settings.notifications", description: "settings.notificationsDescription" }),
  {
    id: "notifyEvents", kind: "custom", keys: ["notifyCompleted", "notifyFailed", "notifyCancelled", "notifyReview", "notifyApproval"], layout: "stacked",
    section: "general", topic: "notifications", block: "notifyWhen", label: "settings.notifyEvents", disabledWhen: notificationsOff,
  },
  onOff("notifySubtasks", { section: "general", topic: "notifications", block: "notifyWhen", label: "settings.notifySubtasks", disabledWhen: notificationsOff }),
  onOff("notifyJobs", {
    section: "general", topic: "notifications", block: "notifyWhen", label: "settings.notifyJobs", description: "settings.notifyJobsDescription", disabledWhen: notificationsOff,
  }),
  onOff("notifyWorkItems", {
    section: "general", topic: "notifications", block: "notifyWhen", label: "settings.notifyWorkItems", description: "settings.notifyWorkItemsDescription", disabledWhen: notificationsOff,
  }),
  {
    id: "costAlert", kind: "custom", keys: ["costAlertUsd"], layout: "inline",
    section: "general", topic: "notifications", block: "notifyWhen", label: "settings.costAlert", description: "settings.costAlertDescription", disabledWhen: notificationsOff,
  },
  choice("notifyChannel", NOTIFY_CHANNELS, (v, t) => t(`settings.notifyChannel.${v}`), {
    section: "general", topic: "notifications", block: "notifyHow", label: "settings.notifyChannel", description: "settings.notifyChannelDescription",
  }),
  onOff("notifySound", { section: "general", topic: "notifications", block: "notifyHow", label: "settings.notifySound", disabledWhen: notificationsOff }),
  {
    id: "notifyPermission", kind: "custom", keys: [], layout: "inline",
    section: "general", topic: "notifications", block: "notifyHow", label: "settings.notifyPermission", description: "settings.notifyPermissionDescription",
    disabledWhen: notificationsOff,
  },
  {
    id: "dnd", kind: "custom", keys: [], layout: "inline",
    section: "general", topic: "notifications", block: "notifyHow", label: "dnd.label", description: "dnd.description",
  },
  {
    id: "notifyTest", kind: "custom", keys: [], layout: "inline",
    section: "general", topic: "notifications", block: "notifyHow", label: "settings.notifyTestRow", description: "settings.notifyTestDescription",
  },
  choice("summaryTime", SUMMARY_TIMES, (v, t) => (v === "off" ? t("settings.notificationsOff") : v), {
    section: "general", topic: "notifications", block: "summary", label: "settings.summaryTime", description: "settings.summaryTimeDescription", disabledWhen: notificationsOff,
  }, "select"),

  {
    id: "agent", kind: "choice", keys: ["agent"], section: "models", label: "settings.defaultAgent",
    options: () => Object.entries(AGENT_LABEL),
    get: (s) => s.agent,
    set: (v) => (isAgentKind(v) ? { agent: v as AgentKind } : null),
  },
  {
    id: "defaultModels", kind: "custom", keys: ["defaultModels"], layout: "stacked",
    section: "models", agent: "each", label: "settings.defaultModels", description: "settings.defaultModelsHint",
  },
  { id: "modelLevels", kind: "panel", section: "models", label: "levels.title", description: "levels.description" },
  { id: "compaction", kind: "panel", section: "models", agent: "each", label: "compaction.title", description: "compaction.description" },
  { id: "codeMode", kind: "panel", section: "models", agent: "claude_code", label: "codeMode.title", description: "codeMode.description" },
  { id: "blockedModels", kind: "panel", section: "models", agent: "each", label: "blockedModels.title", description: "blockedModels.description" },

  // work/delegate
  choice("autonomy", AUTONOMIES, (v, t) => t(`delegate.autonomy.${v}`), {
    section: "work", topic: "delegate", block: "delegate", label: "settings.defaultAutonomy", description: "settings.autonomyDescription",
  }),
  choice("delegateMode", DELEGATE_MODE_DEFAULTS, (v, t) => t(v === "none" ? "settings.delegateModeNone" : `delegate.mode.${v}`), {
    section: "work", topic: "delegate", block: "delegate", label: "settings.delegateMode", description: "settings.delegateModeDescription",
  }, "select"),
  onOff("delegateIsolated", { section: "work", topic: "delegate", block: "delegate", label: "settings.delegateIsolated", description: "settings.delegateIsolatedDescription" }),
  onOff("chatIsolated", { section: "work", topic: "delegate", block: "delegate", label: "settings.chatIsolated", description: "settings.chatIsolatedDescription" }),
  choice("taskTimeout", TASK_TIMEOUTS, minutes, {
    section: "work", topic: "delegate", block: "delegate", label: "settings.taskTimeout", description: "settings.taskTimeoutDescription",
  }, "select"),
  onOff("delegateOptionsOpen", { section: "work", topic: "delegate", block: "delegateWindow", label: "settings.delegateOptionsOpen", description: "settings.delegateOptionsOpenDescription" }),
  onOff("warnDuplicatePrompt", { section: "work", topic: "delegate", block: "delegateWindow", label: "settings.warnDuplicatePrompt", description: "settings.warnDuplicatePromptDescription" }),
  onOff("embeddedDaemonHint", { section: "work", topic: "delegate", block: "delegateWindow", label: "settings.embeddedDaemonHint", description: "settings.embeddedDaemonHintDescription" }),
  { id: "worktreeInclude", kind: "panel", section: "work", topic: "delegate", block: "everyAgent", label: "worktreeInclude.enable", description: "worktreeInclude.description" },
  { id: "agentPreferences", kind: "panel", section: "work", topic: "delegate", block: "everyAgent", label: "agentPreferences.title", description: "agentPreferences.description" },

  // work/planning
  onOff("boardTreeCost", { section: "work", topic: "planning", block: "board", impact: "board", label: "settings.boardTreeCost", description: "settings.boardTreeCostDescription" }),
  onOff("boardSubtasks", { section: "work", topic: "planning", block: "board", impact: "board", label: "settings.boardSubtasks", description: "settings.boardSubtasksDescription" }),
  onOff("boardSprint", { section: "work", topic: "planning", block: "board", impact: "board", label: "settings.boardSprint", description: "settings.boardSprintDescription" }),
  {
    id: "coordinatorPreset", kind: "custom", keys: ["coordinatorPreset"], layout: "inline",
    section: "work", topic: "planning", block: "planItems", impact: "board", label: "settings.coordinatorPreset", description: "settings.coordinatorPresetDescription",
  },
  choice("commentOnClose", COMMENT_ON_CLOSE, (v, t) => t(`settings.commentOnClose.${v}`), {
    section: "work", topic: "planning", block: "planItems", impact: "board", label: "settings.commentOnClose", description: "settings.commentOnCloseDescription",
  }),
  onOff("taskItemTitle", { section: "work", topic: "planning", block: "planItems", impact: "board", label: "settings.taskItemTitle", description: "settings.taskItemTitleDescription" }),
  choice("workTrail", WORK_TRAILS, (v, t) => t(`settings.workTrail.${v}`), {
    section: "work", topic: "planning", block: "workPlaces", impact: "conversation", label: "settings.workTrail", description: "settings.workTrailDescription",
  }),
  onOff("workOnCards", { section: "work", topic: "planning", block: "workPlaces", impact: "board", label: "settings.workOnCards", description: "settings.workOnCardsDescription" }),
  onOff("workInPalette", { section: "work", topic: "planning", block: "workPlaces", impact: "header", label: "settings.workInPalette", description: "settings.workInPaletteDescription" }),
  onOff("workInUsage", { section: "work", topic: "planning", block: "workPlaces", impact: "header", label: "settings.workInUsage", description: "settings.workInUsageDescription" }),
  { id: "labelRules", kind: "panel", manualSave: true, section: "work", topic: "planning", block: "labels", label: "labelRules.title", description: "labelRules.description" },

  // work/monitoring
  choice("startupSeconds", STARTUP_SECONDS, (v, t) => v === "0" ? t("settings.stallOff") : `${v} s`, {
    section: "work", topic: "monitoring", block: "taskHealth", label: "settings.startupSeconds", description: "settings.startupDescription",
  }, "select"),
  choice("stallMinutes", STALL_MINUTES, (v, t) => (v === "0" ? t("settings.stallOff") : minutes(v, t)), {
    section: "work", topic: "monitoring", block: "taskHealth", label: "settings.stallMinutes", description: "settings.stallMinutesDescription",
  }, "select"),
  choice("limitWarnPercent", LIMIT_WARN_PERCENTS, (v, t) => (v === "0" ? t("settings.limitWarnOff") : t("settings.limitWarnPercent", { percent: v })), {
    section: "work", topic: "monitoring", block: "taskHealth", label: "settings.limitWarn", description: "settings.limitWarnDescription",
  }, "select"),
  onOff("liveJobs", { section: "work", topic: "monitoring", block: "live", label: "settings.liveJobs", description: "settings.liveJobsDescription" }),
  {
    id: "liveSkin", kind: "choice", keys: ["liveSkin"], section: "work", topic: "monitoring", block: "live", label: "settings.liveSkin", description: "settings.liveSkinDescription",
    options: () => skinChoices(i18n.language),
    get: (s) => (skinChoices(i18n.language).some(([id]) => id === s.liveSkin) ? s.liveSkin : DEFAULT_SKIN),
    set: (v) => (skinChoices(i18n.language).some(([id]) => id === v) ? { liveSkin: v } : null),
  },
  choice("liveSessionMinutes", LIVE_SESSION_MINUTES, minutes, {
    section: "work", topic: "monitoring", block: "live", label: "settings.liveSessionMinutes", description: "settings.liveSessionMinutesDescription",
  }, "select"),
  choice("commsPendingDays", COMMS_PENDING_DAYS, (v, t) => t("settings.commsPendingDaysValue", { count: Number(v) }), {
    section: "work", topic: "monitoring", block: "comms", label: "settings.commsPendingDays", description: "settings.commsPendingDaysDescription",
  }),
  onOff("commsShowInferred", { section: "work", topic: "monitoring", block: "comms", label: "settings.commsShowInferred", description: "settings.commsShowInferredDescription" }),

  { id: "bots", kind: "panel", section: "work", topic: "bots", label: "botLinks.settings.title", description: "botLinks.settings.description" },

  // conversation/messages
  choice("messageDuringTurn", MESSAGES_DURING_TURN, (v, t) => t(`settings.messageDuringTurn.${v}`), {
    section: "conversation", topic: "messages", block: "write", impact: "conversation", label: "settings.messageDuringTurn", description: "settings.messageDuringTurnDescription",
  }),
  onOff("quoteSelection", { section: "conversation", topic: "messages", block: "write", impact: "conversation", label: "settings.quoteSelection", description: "settings.quoteSelectionDescription" }),
  choice("transcriptLevel", TRANSCRIPT_LEVELS, (v, t) => t(`transcript.level.${v}`), {
    section: "conversation", topic: "messages", block: "read", impact: "conversation", label: "settings.transcriptLevel", description: "settings.transcriptLevelDescription",
  }),
  choice("conversationIndex", CONVERSATION_INDEX, (v, t) => t(`settings.conversationIndex.${v}`), {
    section: "conversation", topic: "messages", block: "read", impact: "convIndex", label: "settings.conversationIndex", description: "settings.conversationIndexDescription",
  }),
  onOff("newMessagesLine", { section: "conversation", topic: "messages", block: "read", impact: "conversation", label: "settings.newMessagesLine", description: "settings.newMessagesLineDescription" }),
  onOff("planOpen", { section: "conversation", topic: "messages", block: "read", impact: "conversation", label: "settings.planOpen", description: "settings.planOpenDescription" }),
  {
    // A largura vem do arrasto da borda do painel: restaurar volta as duas.
    id: "subtaskOpen", kind: "choice", keys: ["subtaskOpen", "subtaskWidth"], section: "conversation", topic: "messages", block: "read", impact: "subtask",
    label: "settings.subtaskOpen", description: "settings.subtaskOpenDescription",
    options: (t) => SUBTASK_OPENS.map((v) => [v, t(`settings.subtaskOpen.${v}`)]),
    get: (s) => s.subtaskOpen,
    set: (v) => (v === "beside" || v === "full" ? { subtaskOpen: v } : null),
  },

  // conversation/voice
  onOff("voiceInput", { section: "conversation", topic: "voice", block: "dictation", impact: "conversation", label: "settings.voiceInput", description: "settings.voiceInputDescription" }),
  { id: "voiceModel", kind: "custom", keys: ["voiceModel"], layout: "inline", section: "conversation", topic: "voice", block: "dictation", impact: "conversation", label: "settings.voiceModel", description: "settings.voiceModelDescription" },
  choice("voiceLanguage", ["pt", "en", "es", "it", "auto"], (v, t) => t(`voice.lang.${v}`), { section: "conversation", topic: "voice", block: "dictation", impact: "conversation", label: "settings.voiceLanguage", description: "settings.voiceLanguageDescription" }),
  onOff("voiceClean", { section: "conversation", topic: "voice", block: "dictation", impact: "conversation", label: "settings.voiceClean", description: "settings.voiceCleanDescription" }),

  // conversation/output
  choice("toolGroups", TOOL_GROUPS, (v, t) => t(`settings.toolGroups.${v}`), {
    section: "conversation", topic: "output", block: "toolCalls", impact: "conversation", label: "settings.toolGroups", description: "settings.toolGroupsDescription",
  }),
  onOff("commandOutput", { section: "conversation", topic: "output", block: "toolCalls", impact: "conversation", label: "settings.commandOutput", description: "settings.commandOutputDescription" }),
  choice("toolDiffs", TOOL_DIFFS, (v, t) => t(`settings.toolDiffs.${v}`), {
    section: "conversation", topic: "output", block: "toolCalls", impact: "conversation", label: "settings.toolDiffs", description: "settings.toolDiffsDescription",
  }),
  choice("toolImages", TOOL_IMAGES, (v, t) => t(`settings.toolImages.${v}`), {
    section: "conversation", topic: "output", block: "media", impact: "conversation", label: "settings.toolImages", description: "settings.toolImagesDescription",
  }),
  choice("toolImageSize", TOOL_IMAGE_SIZES, (v, t) => t(`settings.toolImageSize.${v}`), {
    section: "conversation", topic: "output", block: "media", impact: "conversation", label: "settings.toolImageSize", description: "settings.toolImageSizeDescription",
  }),
  choice("mcpApps", MCP_APPS, (v, t) => t(`settings.mcpApps.${v}`), {
    section: "conversation", topic: "output", block: "media", impact: "conversation", label: "settings.mcpApps", description: "settings.mcpAppsDescription",
  }),

  // conversation/helpers
  { id: "agentPanels", kind: "panel", section: "conversation", topic: "helpers", block: "agentHelp", impact: "conversation", label: "agentPanels.title", description: "agentPanels.description" },
  { id: "agentHelpers", kind: "panel", section: "conversation", topic: "helpers", block: "agentHelp", impact: "conversation", label: "agentHelpers.title", description: "agentHelpers.description" },
  {
    id: "companion", kind: "custom", keys: ["companion"], layout: "stacked", section: "conversation", topic: "helpers", block: "mascots", impact: "conversation",
    label: "settings.companion", description: "settings.companionDescription",
  },
  {
    id: "companionPool", kind: "custom", keys: ["companionPool"], layout: "stacked", section: "conversation", topic: "helpers", block: "mascots", impact: "conversation",
    label: "settings.companionPool", description: "settings.companionPoolDescription", disabledWhen: (s) => s.companion !== "shuffle",
  },
  choice("companionEvery", COMPANION_EVERY, (v, t) => t(`settings.companionEvery.${v}`), {
    section: "conversation", topic: "helpers", block: "mascots", impact: "conversation", label: "settings.companionEvery", description: "settings.companionEveryDescription",
    disabledWhen: (s) => s.companion !== "shuffle",
  }),
  {
    id: "cliMascots", kind: "custom", keys: ["cliMascots"], layout: "stacked", section: "conversation", topic: "helpers", block: "mascots", impact: "conversation",
    label: "settings.cliMascots", description: "settings.cliMascotsDescription",
  },

  {
    id: "openFiles", kind: "choice", keys: ["openFiles"], section: "tools", topic: "editor", block: "editor", impact: "editor",
    label: "settings.openFiles", description: "settings.openFilesDescription",
    options: (t) => [["open", t("settings.openFilesOpen")], ["closed", t("settings.openFilesClosed")]],
    get: (s) => (s.openFiles ? "open" : "closed"),
    set: (v) => (v === "open" || v === "closed" ? { openFiles: v === "open" } : null),
  },
  choice("editorSplit", EDITOR_SPLITS, (v, t) => t(v === "vertical" ? "settings.editorSplitVertical" : "settings.editorSplitHorizontal"), {
    section: "tools", topic: "editor", block: "editor", impact: "editor", label: "settings.editorSplit", description: "settings.editorSplitDescription",
  }),
  onOff("editFiles", { section: "tools", topic: "editor", block: "editor", label: "settings.editFiles", description: "settings.editFilesDescription" }),
  onOff("markdownPreview", { section: "tools", topic: "editor", block: "editor", label: "settings.markdownPreview", description: "settings.markdownPreviewDescription" }),
  {
    id: "fileAssociations", kind: "custom", keys: ["fileAssociations"], layout: "inline", section: "tools", topic: "editor", block: "editor",
    label: "settings.fileAssociations", description: "settings.fileAssociationsDescription",
  },
  onOff("nativeBrowser", { section: "tools", topic: "browser", block: "browser", label: "settings.nativeBrowser", description: "settings.nativeBrowserDescription" }),
  choice("browserLinks", BROWSER_LINKS, (v, t) => t(`settings.browserLinks.${v}`), {
    section: "tools", topic: "browser", block: "browser", label: "settings.browserLinks", description: "settings.browserLinksDescription",
  }),
  choice("browserTabs", BROWSER_TABS, (v, t) => t(`settings.browserTabs.${v}`), {
    section: "tools", topic: "browser", block: "browser", label: "settings.browserTabs", description: "settings.browserTabsDescription",
  }),
  onOff("browserFollow", { section: "tools", topic: "browser", block: "browser", label: "settings.browserFollow", description: "settings.browserFollowDescription" }),
  onOff("browserPresence", { section: "tools", topic: "browser", block: "browser", label: "settings.browserPresence", description: "settings.browserPresenceDescription" }),
  choice("browserSearch", BROWSER_SEARCHES, (v) => SEARCH_LABEL[v], {
    section: "tools", topic: "browser", block: "browser", label: "settings.browserSearch", description: "settings.browserSearchDescription",
  }),

  { id: "claudeAccounts", kind: "panel", section: "models", agent: "claude_code", label: "claudeAccounts.title", description: "claudeAccounts.description" },
  {
    id: "claudeAccount", kind: "custom", keys: ["claudeAccount"], layout: "inline",
    section: "models", agent: "claude_code", label: "settings.claudeAccount", description: "settings.claudeAccountDescription",
  },

  { id: "plugins", kind: "panel", section: "extensions", topic: "plugins", label: "plugins.title", description: "plugins.description" },
  { id: "connections", kind: "panel", section: "extensions", topic: "connections", label: "connections.title", description: "connections.description" },
  { id: "skills", kind: "panel", section: "extensions", topic: "skills", label: "skills.title", description: "skills.description" },
  {
    id: "repoStatusRefreshMinutes", kind: "choice", keys: ["repoStatusRefreshMinutes"], control: "select",
    section: "extensions", topic: "providers", block: "repos", label: "settings.repoStatusRefreshMinutes", description: "settings.repoStatusRefreshMinutesDescription",
    options: (t) => REPO_STATUS_REFRESH_MINUTES.map((m) => [String(m), timeoutLabel(m, t)] as const),
    get: (s) => String(s.repoStatusRefreshMinutes),
    set: (v) => {
      const value = REPO_STATUS_REFRESH_MINUTES.find((m) => String(m) === v);
      return value === undefined ? null : { repoStatusRefreshMinutes: value };
    },
  },
  { id: "integrations", kind: "panel", manualSave: true, section: "extensions", topic: "providers", block: "integrations", label: "settings.tab.integrations", description: "integrations.description" },
  onOff("workItemShortTitles", {
    section: "extensions", topic: "providers", block: "workItems", label: "settings.workItemShortTitles", description: "settings.workItemShortTitlesDescription",
  }),
  {
    id: "workItemBlockedTags", kind: "custom", keys: ["workItemBlockedTags"], layout: "inline",
    section: "extensions", topic: "providers", block: "workItems", label: "settings.workItemBlockedTags", description: "settings.workItemBlockedTagsDescription",
  },
  onOff("showModelBenchmarks", {
    section: "extensions", topic: "benchmarks", block: "benchmarks", label: "settings.showModelBenchmarks", description: "settings.showModelBenchmarksDescription",
  }),
  { id: "benchmarks", kind: "panel", section: "extensions", topic: "benchmarks", block: "benchmarks", label: "benchmarks.title", description: "benchmarks.description" },

  onOff("storeCheck", { section: "extensions", topic: "store", block: "store", label: "settings.storeCheck", description: "settings.storeCheckDescription" }),
  onOff("storeAutoUpdate", { section: "extensions", topic: "store", block: "store", label: "settings.storeAutoUpdate", description: "settings.storeAutoUpdateDescription" }),

  { id: "vault", kind: "panel", section: "security", topic: "vault", label: "vault.title", description: "vault.description" },
  { id: "apiTokens", kind: "panel", section: "security", topic: "tokens", label: "apiTokens.title", description: "apiTokens.description" },
  { id: "assistantLevel", kind: "panel", section: "security", topic: "assistant", label: "assistant.settings.title", description: "assistant.settings.description" },

  { id: "system", kind: "panel", section: "system", topic: "diagnostics", label: "settings.tab.system", description: "settings.system.description" },
  onOff("updateCheck", { section: "system", topic: "updates", block: "updates", label: "settings.updateCheck", description: "settings.updateCheckDescription" }),
  onOff("updateNews", { section: "system", topic: "updates", block: "updates", label: "settings.updateNews", description: "settings.updateNewsDescription" }),
  { id: "updateChannel", kind: "custom", keys: [], layout: "inline", section: "system", topic: "updates", block: "updates", label: "settings.updateChannel", description: "settings.updateChannelDescription" },
  { id: "updateNow", kind: "custom", keys: [], layout: "inline", section: "system", topic: "updates", block: "updates", label: "settings.updateNow", description: "settings.updateNowDescription" },
  { id: "resourceLimits", kind: "panel", section: "system", topic: "limits", block: "resources", label: "resourceLimits.title", description: "resourceLimits.description" },
  { id: "subtaskLimits", kind: "panel", section: "system", topic: "limits", block: "subtasks", label: "subtaskLimits.title", description: "subtaskLimits.description" },
  choice("costDisplay", COST_DISPLAYS, (v, t) => t(`settings.costDisplay.${v}`), {
    section: "system", topic: "maintenance", block: "cost", label: "settings.costDisplay", description: "settings.costDisplayDescription",
  }),
  { id: "maintenance", kind: "panel", section: "system", topic: "maintenance", block: "maintenance", label: "settings.tab.maintenance", description: "maintenance.description" },
  { id: "closeWhenMerged", kind: "panel", section: "system", topic: "maintenance", block: "maintenance", label: "closeWhenMerged.enable", description: "closeWhenMerged.description" },
  { id: "buildCleanup", kind: "panel", section: "system", topic: "maintenance", block: "maintenance", label: "buildCleanup.title", description: "buildCleanup.description" },
  { id: "historyRetention", kind: "panel", section: "system", topic: "maintenance", block: "maintenance", label: "historyRetention.title", description: "historyRetention.description" },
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

const AREA_TOPICS = new Map<SettingsSection, readonly SettingsTopic[]>(
  SETTINGS_AREAS.map((area) => [area.id, area.topics]),
);

/** Os tópicos (subpáginas) de uma área; vazio em `models`, que usa páginas por CLI. */
export function areaTopics(section: SettingsSection): readonly SettingsTopic[] {
  return AREA_TOPICS.get(section) ?? [];
}

/** A visão padrão ao abrir uma área: o primeiro tópico, ou a própria área (`models`). */
export function defaultAreaView(section: SettingsSection): string {
  const first = areaTopics(section)[0];
  return first ? `${section}/${first}` : section;
}

const LEGACY_TAB_VIEW: Record<string, string> = {
  general: "general/general",
  appearance: "appearance/theme",
  sidebar: "appearance/sidebar",
  details: "conversation/details",
  shortcuts: "general/shortcuts",
  notifications: "general/notifications",
  models: "models",
  autonomy: "work/delegate",
  tasks: "work/delegate",
  bots: "work/bots",
  skills: "extensions/skills",
  connections: "extensions/connections",
  vault: "security/vault",
  conversation: "conversation/messages",
  editor: "tools/editor",
  terminal: "tools/terminal",
  services: "tools/services",
  planning: "work/planning",
  monitoring: "work/monitoring",
  comms: "work/monitoring",
  integrations: "extensions/providers",
  benchmarks: "extensions/benchmarks",
  plugins: "extensions/plugins",
  cost: "system/maintenance",
  tokens: "security/tokens",
  maintenance: "system/maintenance",
  system: "system/diagnostics",
  work: "work/delegate",
  tools: "tools/terminal",
  extensions: "extensions/plugins",
  security: "security/vault",
};

/** Converte um nome de aba (novo, legado ou `área/tópico`) na visão válida do diálogo. */
export function resolveSettingsView(value: unknown): string | undefined {
  if (typeof value !== "string" || !value) return undefined;
  if (value === "modified") return "modified";
  const [head, tail] = value.split("/");
  if (tail && SETTINGS_SECTIONS.includes(head as SettingsSection)) {
    const section = head as SettingsSection;
    if (section === "models" && isAgentKind(tail)) return agentView(tail);
    if (section === "extensions" && tail.startsWith("plugin:")) return `${section}/${tail}`;
    if ((areaTopics(section) as readonly string[]).includes(tail)) return `${section}/${tail}`;
    return defaultAreaView(section);
  }
  return LEGACY_TAB_VIEW[value];
}

/** Onde a configuração mora: o tópico da área, ou a página do agent (a do padrão, quando cada um tem a sua). */
export function settingView(def: SettingDef, settings: UserSettings): string {
  if (def.agent) return agentView(def.agent === "each" ? settings.agent : def.agent);
  return def.topic ? `${def.section}/${def.topic}` : defaultAreaView(def.section);
}

/** Rótulo legível da localização de uma configuração (ex: "Aparência › Tipografia"). */
export function settingLocation(def: SettingDef, t: TFunction): string {
  const area = t(`settings.tab.${def.section}`);
  if (def.agent) return def.agent === "each" ? area : `${area} › ${AGENT_LABEL[def.agent]}`;
  if (def.topic) return `${area} › ${t(`settings.topic.${def.topic}`)}`;
  return area;
}

/** A página de um agent, dentro da seção CLIs. */
export const agentView = (agent: AgentKind) => `models/${agent}`;

export function normalizeSearch(text: string): string {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

const aliases: Record<string, string> = {
  fonts: "letras tipografia fontes typography typeface fonts",
  motion: "animações animação transitions animations",
  layout: "layout espaçamento animações rostos faces",
  faces: "avatar avatares avatars rostos",
  cliFaces: "avatar avatares avatars rostos",
  chartColors: "paleta palette uso custo contexto tokens barras usage cost context bars",
  theme: "cores colors colour claro escuro dark light vidro glass",
  conversation: "chat conversa mensagens messages transcript",
  messages: "chat conversa mensagens messages transcript",
  voice: "voz microfone ditado ditar falar fala voice microphone dictation speech speak",
  output: "ferramentas comandos edições diffs imagens tools commands edits images",
  helpers: "companheiro mascote sugestões painéis companion mascot suggestions panels",
  work: "trabalho delegação delegar tarefas tasks delegation planejamento monitoramento",
  delegate: "autonomia permissões segurança sandbox isolation limits delegação delegar tarefas tasks delegation",
  models: "cli agentes modelos models contas accounts",
  taskTimeout: "timeout prazo limite",
  tools: "ferramentas terminal editor serviços navegador browser",
  browser: "navegador browser web",
  connections: "mcp servidores servers",
  security: "segurança cofre tokens assistente",
  vault: "chaveiro credenciais segredos senha secret keyring",
  shortcuts: "hotkeys keybindings teclado",
  extensions: "extensões plugins conexões skills provedores integrações benchmarks",
  providers: "integrações integrations github azure devops gh az gitlab jira issues webhook webhooks slack discord ntfy",
  benchmarks: "artificial analysis preços prices",
  monitoring: "monitoramento monitoring acompanhamento comunicação comms",
  notifications: "alertas avisos alerts",
  diagnostics: "sistema system daemon ambiente environment diagnóstico",
  maintenance: "uso custos cost manutenção maintenance limpeza",
  closeDaemon: "daemon janela segundo plano bandeja sair background tray quit window",
  updateCheck: "atualizar atualização nova versão upgrade update release",
  updateNews: "changelog novidades notas versão release what's new",
  updateChannel: "canal channel beta estável stable release atualização teste preview",
  updateNow: "atualizar atualização nova versão upgrade update release",
  agentHelpers: "avisos avisar sugestão sugerir limite plano renovar continuar próximos passos resumo mcp branch notes suggest limit resume wrap",
  awake: "dormir suspender suspensão hibernar energia bateria tomada tampa sleep suspend battery power inhibit caffeine",
  resourceLimits: "travando lento engasgo ram processador desempenho performance cgroup slow memory limites limits",
  worktreeInclude: "env gitignore ignorados ignored segredos secrets",
  closeWhenMerged: "worktree PR pull request mesclado merge mesclar encerrar concluir disco espaço merged close finish disk space",
  buildCleanup: "disco espaço worktree target build compilação cargo rust limpar limpeza disk space clean compile",
  historyRetention: "histórico banco espaço disco retenção encurtar diminuir history database space disk retention shorten trim",
  subtaskLimits: "subtarefas esperas delegar fila limites limits subtasks watches",
};

/** As outras palavras que levam a uma configuração, para a paleta. */
export const settingKeywords = (def: SettingDef): string[] => aliases[def.id]?.split(" ") ?? [];

/**
 * Cada palavra buscada precisa começar alguma palavra do rótulo, da descrição, das opções ou do nome da
 * seção/tópico. Por início de palavra, e não por trecho: "tema" não acha "Sistema".
 */
export function searchSettings(query: string, t: TFunction): SettingDef[] {
  const words = searchWords(query);
  if (words.length === 0) return [];
  return SETTINGS.filter((def) => {
    const text = normalizeSearch([
      t(def.label),
      def.description ? t(def.description) : "",
      t(`settings.tab.${def.section}`),
      def.topic ? t(`settings.topic.${def.topic}`) : "",
      def.block ? t(`settings.block.${def.block}`) : "",
      def.topic ? aliases[def.topic] ?? "" : "",
      def.block ? aliases[def.block] ?? "" : "",
      aliases[def.id] ?? "",
      aliases[def.section] ?? "",
      def.kind === "choice" ? def.options(t).map(([, label]) => label).join(" ") : "",
    ].join(" "));
    return matchesWords(words, text);
  });
}

/** Uma página ou um bloco dela, que a busca oferece em "Ir para". */
export type SettingsPlace = { view: string; section: SettingsSection; topic?: SettingsTopic; block?: SettingsBlock; label: string; location?: string };

/** As páginas e os blocos cujo nome ou apelido casa com a busca, na ordem da janela. O bloco com o nome da própria página não se repete. */
export function searchPlaces(query: string, t: TFunction): SettingsPlace[] {
  const words = searchWords(query);
  if (words.length === 0) return [];
  const matches = (label: string, id: string) => matchesWords(words, normalizeSearch(`${label} ${aliases[id] ?? ""}`));
  return SETTINGS_AREAS.flatMap(({ id: section, topics }) => {
    const area = t(`settings.tab.${section}`);
    if (topics.length === 0) return matches(area, section) ? [{ view: section, section, label: area }] : [];
    return topics.flatMap((topic): SettingsPlace[] => {
      const page = { view: `${section}/${topic}`, section, topic };
      const title = t(`settings.topic.${topic}`);
      const blocks = new Set(SETTINGS.flatMap((def) => (def.section === section && def.topic === topic && def.block ? [def.block] : [])));
      return [
        ...(matches(title, topic) ? [{ ...page, label: title, location: area }] : []),
        ...[...blocks].flatMap((block) => {
          const label = t(`settings.block.${block}`);
          return label !== title && matches(label, block) ? [{ ...page, block, label, location: `${area} › ${title}` }] : [];
        }),
      ];
    });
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
