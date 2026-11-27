import { KeymapSettings } from "@/components/KeymapSettings";
import { useEffect, useState } from "react";
import { useCommand } from "@/lib/commands";
import { MaintenancePanel } from "@/components/MaintenancePanel";
import { WebhookSettings } from "@/components/WebhookSettings";
import { CodeIndexSettings } from "@/components/CodeIndexSettings";
import { LabelRulesSettings } from "@/components/LabelRulesSettings";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { useTranslation } from "react-i18next";
import { BellIcon, CheckIcon, RefreshCwIcon, SettingsIcon } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { AGENT_LABEL, DAEMON_ADDR, api, isAgentKind, type AgentKind, type FormatStats, type IntegrationSettings } from "@/api";
import { useAgentVersion, useAgents, useHealth, useIntegrationSettings, useSaveIntegrationSettings, useSystem, useSystemTools } from "@/lib/daemon";
import { IntegrationsSettings } from "./IntegrationsSettings";
import { TerminalEffectsField } from "./TerminalEffectsField";
import { bytes, cost, count, dateTime, money } from "@/lib/format";
import { useResourceUsage, usageParts } from "@/lib/services";
import { cx } from "@/lib/cx";
import { notifyTest } from "@/lib/notify";
import { timeoutLabel } from "@/lib/timeout";
import { AgentChip } from "./StatusBadge";
import {
  ACCENTS,
  ACTIVITY_INDICATORS,
  SESSION_AGES,
  TASK_TIMEOUTS,
  STALL_MINUTES,
  LIVE_SESSION_MINUTES,
  LIMIT_WARN_PERCENTS,
  COMMS_PENDING_DAYS,
  REPO_STATUS_REFRESH_MINUTES,
  SUMMARY_TIMES,
  SESSION_ACTIVITY,
  CODE_FONT_SIZES,
  DEFAULT_SETTINGS,
  DENSITIES,
  FONT_SIZES,
  isOneOf,
  MOTIONS,
  NOTIFY_CHANNELS,
  PRESETS,
  ACCENT_BLOCKS,
  RADII,
  THEMES,
  type UserSettings,
} from "@/lib/user-settings";

const TABS = ["general", "appearance", "sidebar", "tasks", "shortcuts", "notifications", "accounts", "integrations", "maintenance", "system"] as const;
type SettingsTab = (typeof TABS)[number];

export function SettingsDialog({
  settings,
  onSave,
  onPreview,
}: {
  settings: UserSettings;
  onSave: (next: UserSettings) => void;
  onPreview: (draft: UserSettings | null) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(settings);
  const [saveFailed, setSaveFailed] = useState(false);
  const [tab, setTab] = useState<SettingsTab>("general");
  // As integrações ficam no daemon: o rascunho começa do que ele guarda e só é gravado ao salvar.
  const integrations = useIntegrationSettings(open);
  const saveIntegrations = useSaveIntegrationSettings();
  const [integrationsDraft, setIntegrationsDraft] = useState<IntegrationSettings | null>(null);
  const [integrationsError, setIntegrationsError] = useState<string | null>(null);
  const savedIntegrations = integrations.data?.settings;
  const integrationsValue = integrationsDraft ?? savedIntegrations;

  useEffect(() => onPreview(open ? draft : null), [open, draft, onPreview]);

  const set = <K extends keyof UserSettings>(key: K, value: UserSettings[K]) =>
    setDraft((current) => ({ ...current, [key]: value }));

  const change = (next: boolean) => {
    if (next) {
      setDraft(settings);
      setSaveFailed(false);
      setIntegrationsDraft(null);
      setIntegrationsError(null);
    }
    setOpen(next);
  };
  useCommand("settings", (payload) => {
    change(true);
    const tab = (payload as { tab?: unknown } | undefined)?.tab;
    if (isOneOf(TABS, tab)) setTab(tab);
  });

  return (
    <Dialog open={open} onOpenChange={change}>
      <DialogTrigger aria-label={t("settings.title")} title={t("settings.title")}>
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="flex h-[min(53rem,calc(100dvh-2rem))] w-[min(44rem,calc(100vw-2rem))] flex-col overflow-hidden">
        <form className="flex min-h-0 flex-1 flex-col gap-5" onSubmit={async (event) => {
          event.preventDefault();
          setIntegrationsError(null);
          if (integrationsDraft && JSON.stringify(integrationsDraft) !== JSON.stringify(savedIntegrations)) {
            try {
              await saveIntegrations.mutateAsync(integrationsDraft);
            } catch (e) {
              setIntegrationsError(e instanceof Error ? e.message : "");
              setTab("integrations");
              return;
            }
          }
          try {
            onSave(draft);
            setOpen(false);
          } catch {
            setSaveFailed(true);
          }
        }}>
          <div className="flex shrink-0 flex-col gap-1">
            <DialogTitle>{t("settings.title")}</DialogTitle>
            <DialogDescription>{t("settings.description")}</DialogDescription>
          </div>
          <Tabs
            value={tab}
            onValueChange={(v) => isOneOf(TABS, v) && setTab(v)}
            orientation="vertical"
            className="min-h-0 flex-1"
          >
            <TabsList aria-label={t("settings.sections")} className="w-36 shrink-0 py-1">
              {TABS.map((value) => (
                <TabsTab
                  key={value}
                  value={value}
                  className="shrink-0 justify-start text-left data-selected:border-primary"
                >
                  {t(`settings.tab.${value}`)}
                </TabsTab>
              ))}
            </TabsList>

            <TabsPanel value="general" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <Choice
                label={t("settings.language")}
                value={draft.language}
                options={[["en", t("settings.english")], ["pt-BR", t("settings.portuguese")], ["system", t("settings.system")]]}
                onChange={(v) => (v === "en" || v === "pt-BR" || v === "system") && set("language", v)}
              />
              <Choice
                label={t("settings.titleCounts")}
                description={t("settings.titleCountsDescription")}
                value={draft.titleCounts ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("titleCounts", v === "on")}
              />
              <Choice
                label={t("settings.showCostToday")}
                description={t("settings.showCostTodayDescription")}
                value={draft.showCostToday ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("showCostToday", v === "on")}
              />
              <Choice
                label={t("settings.helpBot")}
                description={t("settings.helpBotDescription")}
                value={draft.helpBot ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("helpBot", v === "on")}
              />
              <Choice
                label={t("settings.countSubtasks")}
                description={t("settings.countSubtasksDescription")}
                value={draft.countSubtasks ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("countSubtasks", v === "on")}
              />
              <Choice
                label={t("settings.boardTreeCost")}
                description={t("settings.boardTreeCostDescription")}
                value={draft.boardTreeCost ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("boardTreeCost", v === "on")}
              />
              <Choice
                label={t("settings.boardSubtasks")}
                description={t("settings.boardSubtasksDescription")}
                value={draft.boardSubtasks ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("boardSubtasks", v === "on")}
              />
            </TabsPanel>

            <TabsPanel value="appearance" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <p className="text-muted-fg text-sm">{t("settings.preview")}</p>
              <Choice
                label={t("settings.mode")}
                value={draft.theme}
                options={[["system", t("settings.system")], ["light", t("settings.light")], ["dark", t("settings.dark")]]}
                onChange={(v) => isOneOf(THEMES, v) && set("theme", v)}
              />
              <Field>
                <FieldLabel>{t("settings.theme")}</FieldLabel>
                <RadioGroup
                  value={draft.preset}
                  onValueChange={(v) => isOneOf(PRESETS, v) && set("preset", v)}
                  className="grid grid-cols-2 gap-2 sm:grid-cols-4"
                >
                  {PRESETS.map((preset) => (
                    <label
                      key={preset}
                      className="border-line flex flex-col gap-2 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary"
                    >
                      <ThemePreview preset={preset} />
                      <span className="flex items-center gap-2">
                        <Radio value={preset}>
                          <RadioIndicator />
                        </Radio>
                        {PRESET_LABEL[preset] ? t(PRESET_LABEL[preset]) : "Indigo"}
                      </span>
                    </label>
                  ))}
                </RadioGroup>
              </Field>
              <Field>
                <FieldLabel>{t("settings.accent")}</FieldLabel>
                <RadioGroup
                  value={draft.accent}
                  onValueChange={(v) => isOneOf(ACCENTS, v) && set("accent", v)}
                  className="grid grid-cols-3 gap-2"
                >
                  {ACCENTS.map((accent) => (
                    <label key={accent} className="border-line flex items-center gap-2 border px-2 py-1.5 has-[[data-checked]]:border-primary">
                      <Radio value={accent}>
                        <RadioIndicator />
                      </Radio>
                      <span aria-hidden="true" data-av-swatch={accent} className="size-3 shrink-0 rounded-pill" />
                      {t(`settings.accent.${accent}`)}
                    </label>
                  ))}
                </RadioGroup>
              </Field>
              <Choice
                label={t("settings.accentBlocks")}
                value={draft.accentBlocks}
                options={ACCENT_BLOCKS.map((level) => [level, t(`settings.accentBlocks.${level}`)] as const)}
                onChange={(v) => isOneOf(ACCENT_BLOCKS, v) && set("accentBlocks", v)}
              />
              <Choice
                label={t("settings.fontSize")}
                value={draft.fontSize}
                options={[["sm", t("settings.small")], ["md", t("settings.medium")], ["lg", t("settings.large")]]}
                onChange={(v) => isOneOf(FONT_SIZES, v) && set("fontSize", v)}
              />
              <Choice
                label={t("settings.density")}
                value={draft.density}
                options={[["comfortable", t("settings.comfortable")], ["compact", t("settings.compact")]]}
                onChange={(v) => isOneOf(DENSITIES, v) && set("density", v)}
              />
              <Choice
                label={t("settings.radius")}
                value={draft.radius}
                options={[["none", t("settings.none")], ["sm", t("settings.small")], ["md", t("settings.medium")]]}
                onChange={(v) => isOneOf(RADII, v) && set("radius", v)}
              />
              <Choice
                label={t("settings.codeFontSize")}
                description={t("settings.pixels")}
                value={draft.codeFontSize}
                options={CODE_FONT_SIZES.map((size) => [size, size])}
                onChange={(v) => isOneOf(CODE_FONT_SIZES, v) && set("codeFontSize", v)}
              />
              <Choice
                label={t("settings.terminalFullBleed")}
                description={t("settings.terminalFullBleedDescription")}
                value={draft.terminalFullBleed ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("terminalFullBleed", v === "on")}
              />
              <TerminalEffectsField
                effects={draft.terminalEffects}
                code={draft.terminalShaderCode}
                onEffectsChange={(effects) => set("terminalEffects", effects)}
                onCodeChange={(code) => set("terminalShaderCode", code)}
              />
              <Choice
                label={t("settings.serviceLogColors")}
                description={t("settings.serviceLogColorsDescription")}
                value={draft.serviceLogColors ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("serviceLogColors", v === "on")}
              />
              <Choice
                label={t("settings.serviceLogCompact")}
                description={t("settings.serviceLogCompactDescription")}
                value={draft.serviceLogCompact ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("serviceLogCompact", v === "on")}
              />
              <Choice
                label={t("settings.serviceUsage")}
                description={t("settings.serviceUsageDescription")}
                value={draft.serviceUsage ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("serviceUsage", v === "on")}
              />
              <Choice
                label={t("settings.reduceMotion")}
                value={draft.reduceMotion}
                options={[["system", t("settings.followSystem")], ["always", t("settings.always")], ["never", t("settings.never")]]}
                onChange={(v) => isOneOf(MOTIONS, v) && set("reduceMotion", v)}
              />
              <Choice
                label={t("settings.toolWindowStripes")}
                description={t("settings.toolWindowStripesDescription")}
                value={draft.toolWindowStripes ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("toolWindowStripes", v === "on")}
              />
            </TabsPanel>

            <TabsPanel value="sidebar" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <Choice
                label={t("settings.activityIndicator")}
                description={t("settings.activityIndicatorDescription")}
                value={draft.activityIndicator}
                options={[["count", t("settings.activityCount")], ["dot", t("settings.activityDot")]]}
                onChange={(v) => isOneOf(ACTIVITY_INDICATORS, v) && set("activityIndicator", v)}
              />
              <Choice
                label={t("settings.sessionMaxAge")}
                description={t("settings.sessionMaxAgeDescription")}
                value={draft.sessionMaxAge}
                options={SESSION_AGES.map((age) => [age, age === "0" ? t("settings.sessionMaxAge.all") : t("settings.sessionMaxAge.days", { count: Number(age) })])}
                onChange={(v) => isOneOf(SESSION_AGES, v) && set("sessionMaxAge", v)}
              />
              <Choice
                label={t("settings.showTaskSessions")}
                description={t("settings.showTaskSessionsDescription")}
                value={draft.showTaskSessions ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("showTaskSessions", v === "on")}
              />
              <Choice
                label={t("settings.sessionActivity")}
                description={t("settings.sessionActivityDescription")}
                value={draft.sessionActivity}
                options={[["recent", t("settings.sessionActivity.recent")], ["terminal", t("settings.sessionActivity.terminal")]]}
                onChange={(v) => isOneOf(SESSION_ACTIVITY, v) && set("sessionActivity", v)}
              />
            </TabsPanel>

            <TabsPanel value="tasks" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <p className="text-muted-fg text-sm">{t("settings.taskDefaults")}</p>
              <Choice
                label={t("settings.defaultAgent")}
                value={draft.agent}
                options={Object.entries(AGENT_LABEL)}
                onChange={(v) => isAgentKind(v) && set("agent", v)}
              />
              <fieldset className="flex flex-col gap-2">
                <legend className="mb-1 text-sm">{t("settings.defaultModels")}</legend>
                {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => (
                  <Field key={agent}>
                    <FieldLabel>{t("settings.defaultModelFor", { agent: AGENT_LABEL[agent] })}</FieldLabel>
                    <Input
                      value={draft.defaultModels[agent] ?? ""}
                      placeholder={t("settings.defaultModelCli")}
                      onChange={(e) => {
                        const value = e.currentTarget.value;
                        setDraft((d) => {
                          const models = { ...d.defaultModels };
                          if (value.trim()) models[agent] = value.trim();
                          else delete models[agent];
                          return { ...d, defaultModels: models };
                        });
                      }}
                    />
                  </Field>
                ))}
                <p className="text-muted-fg text-xs">{t("settings.defaultModelsHint")}</p>
              </fieldset>
              <Choice
                label={t("settings.defaultAutonomy")}
                description={t("settings.autonomyDescription")}
                value={draft.autonomy}
                options={[["read_only", t("settings.readOnly")], ["edit", t("settings.edit")]]}
                onChange={(v) => (v === "read_only" || v === "edit") && set("autonomy", v)}
              />
              <Choice
                label={t("settings.stallMinutes")}
                description={t("settings.stallMinutesDescription")}
                value={draft.stallMinutes}
                options={STALL_MINUTES.map((m) => [m, m === "0" ? t("settings.stallOff") : timeoutLabel(Number(m), t)])}
                onChange={(v) => isOneOf(STALL_MINUTES, v) && set("stallMinutes", v)}
              />
              <Choice
                label={t("settings.liveSessionMinutes")}
                description={t("settings.liveSessionMinutesDescription")}
                value={draft.liveSessionMinutes}
                options={LIVE_SESSION_MINUTES.map((m) => [m, timeoutLabel(Number(m), t)])}
                onChange={(v) => isOneOf(LIVE_SESSION_MINUTES, v) && set("liveSessionMinutes", v)}
              />
              <Choice
                label={t("settings.limitWarn")}
                description={t("settings.limitWarnDescription")}
                value={draft.limitWarnPercent}
                options={LIMIT_WARN_PERCENTS.map((p) => [p, p === "0" ? t("settings.limitWarnOff") : t("settings.limitWarnPercent", { percent: p })])}
                onChange={(v) => isOneOf(LIMIT_WARN_PERCENTS, v) && set("limitWarnPercent", v)}
              />
              <Choice
                label={t("settings.taskTimeout")}
                description={t("settings.taskTimeoutDescription")}
                value={draft.taskTimeout}
                options={TASK_TIMEOUTS.map((m) => [m, timeoutLabel(Number(m), t)])}
                onChange={(v) => isOneOf(TASK_TIMEOUTS, v) && set("taskTimeout", v)}
              />
              <Choice
                label={t("settings.openFiles")}
                description={t("settings.openFilesDescription")}
                value={draft.openFiles ? "open" : "closed"}
                options={[["open", t("settings.openFilesOpen")], ["closed", t("settings.openFilesClosed")]]}
                onChange={(v) => v && set("openFiles", v === "open")}
              />
              <Choice
                label={t("settings.editorSplit")}
                description={t("settings.editorSplitDescription")}
                value={draft.editorSplit}
                options={[["vertical", t("settings.editorSplitVertical")], ["horizontal", t("settings.editorSplitHorizontal")]]}
                onChange={(v) => (v === "vertical" || v === "horizontal") && set("editorSplit", v)}
              />
              <Choice
                label={t("settings.warnDuplicatePrompt")}
                description={t("settings.warnDuplicatePromptDescription")}
                value={draft.warnDuplicatePrompt ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("warnDuplicatePrompt", v === "on")}
              />
              <Choice
                label={t("settings.commsPendingDays")}
                description={t("settings.commsPendingDaysDescription")}
                value={draft.commsPendingDays}
                options={COMMS_PENDING_DAYS.map((d) => [d, t("settings.commsPendingDaysValue", { count: Number(d) })])}
                onChange={(v) => isOneOf(COMMS_PENDING_DAYS, v) && set("commsPendingDays", v)}
              />
              <Choice
                label={t("settings.commsShowInferred")}
                description={t("settings.commsShowInferredDescription")}
                value={draft.commsShowInferred ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("commsShowInferred", v === "on")}
              />
              <LabelRulesSettings />
            </TabsPanel>

            <TabsPanel value="shortcuts" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <Choice
                label={t("settings.keyboardShortcuts")}
                description={t("settings.keyboardShortcutsDescription")}
                value={draft.keyboardShortcuts ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("keyboardShortcuts", v === "on")}
              />
              <KeymapSettings value={draft.keymap} onChange={(keymap) => set("keymap", keymap)} />
            </TabsPanel>

            <TabsPanel value="notifications" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <Choice
                label={t("settings.notifications")}
                description={t("settings.notificationsDescription")}
                value={draft.notifications ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("notifications", v === "on")}
              />
              <Choice
                label={t("settings.summaryTime")}
                description={t("settings.summaryTimeDescription")}
                value={draft.summaryTime}
                options={SUMMARY_TIMES.map((v) => [v, v === "off" ? t("settings.notificationsOff") : v])}
                onChange={(v) => isOneOf(SUMMARY_TIMES, v) && set("summaryTime", v)}
              />
              <FieldSet disabled={!draft.notifications} className="flex flex-col gap-2">
                <FieldLegend>{t("settings.notifyEvents")}</FieldLegend>
                {(["notifyCompleted", "notifyFailed", "notifyCancelled", "notifyReview"] as const).map((key) => (
                  <Toggle key={key} label={t(`settings.${key}`)} checked={draft[key]} onChange={(v) => set(key, v)} />
                ))}
              </FieldSet>
              <Toggle
                label={t("settings.notifySubtasks")}
                checked={draft.notifySubtasks}
                disabled={!draft.notifications}
                onChange={(v) => set("notifySubtasks", v)}
              />
              <Choice
                label={t("settings.notifyChannel")}
                description={t("settings.notifyChannelDescription")}
                value={draft.notifyChannel}
                options={NOTIFY_CHANNELS.map((channel) => [channel, t(`settings.notifyChannel.${channel}`)])}
                onChange={(v) => isOneOf(NOTIFY_CHANNELS, v) && set("notifyChannel", v)}
              />
              <Toggle
                label={t("settings.notifySound")}
                checked={draft.notifySound}
                disabled={!draft.notifications}
                onChange={(v) => set("notifySound", v)}
              />
              <Field>
                <FieldLabel>{t("settings.costAlert")}</FieldLabel>
                <Input
                  type="number"
                  min={0}
                  step="0.5"
                  inputMode="decimal"
                  value={draft.costAlertUsd != null ? String(draft.costAlertUsd) : ""}
                  placeholder={t("settings.costAlertOff")}
                  disabled={!draft.notifications}
                  onChange={(e) => {
                    const value = Number.parseFloat(e.currentTarget.value);
                    set("costAlertUsd", Number.isFinite(value) && value > 0 ? value : null);
                  }}
                  className="w-32"
                />
                <FieldDescription>{t("settings.costAlertDescription")}</FieldDescription>
              </Field>
              <div>
                <Button onClick={() => notifyTest(draft)}>
                  <BellIcon aria-hidden="true" />
                  {t("settings.notifyTest")}
                </Button>
              </div>
              <WebhookSettings />
            </TabsPanel>

            <TabsPanel value="accounts" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <ClaudeAccountsSettings />
            </TabsPanel>

            <TabsPanel value="integrations" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <Choice
                label={t("settings.repoStatusOnlyAttention")}
                description={t("settings.repoStatusOnlyAttentionDescription")}
                value={draft.repoStatusOnlyAttention ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("repoStatusOnlyAttention", v === "on")}
              />
              <Choice
                label={t("settings.repoStatusRefreshMinutes")}
                description={t("settings.repoStatusRefreshMinutesDescription")}
                value={String(draft.repoStatusRefreshMinutes)}
                options={REPO_STATUS_REFRESH_MINUTES.map((m) => [String(m), timeoutLabel(m, t)])}
                onChange={(v) => {
                  const minutes = REPO_STATUS_REFRESH_MINUTES.find((m) => String(m) === v);
                  if (minutes !== undefined) set("repoStatusRefreshMinutes", minutes);
                }}
              />
              {integrationsValue ? (
                <IntegrationsSettings
                  value={integrationsValue}
                  clis={integrations.data?.clis ?? []}
                  onChange={setIntegrationsDraft}
                />
              ) : (
                <p role="status" className={cx("text-sm", integrations.isError ? "text-failed" : "text-muted-fg")}>
                  {integrations.isError ? integrations.error.message : t("integrations.loading")}
                </p>
              )}
              <CodeIndexSettings />
            </TabsPanel>

            <TabsPanel value="maintenance" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <MaintenancePanel />
            </TabsPanel>

            <TabsPanel value="system" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <SystemPanel active={open && tab === "system"} />
            </TabsPanel>
          </Tabs>

          {saveFailed && <p role="alert" className="text-failed text-sm">{t("settings.saveError")}</p>}
          {integrationsError !== null && (
            <p role="alert" className="text-failed text-sm">
              {integrationsError
                ? t("projects.errorWithDetail", { message: t("integrations.saveError"), detail: integrationsError })
                : t("integrations.saveError")}
            </p>
          )}
          <div className="border-line flex shrink-0 flex-wrap justify-end gap-2 border-t pt-4">
            <Button onClick={() => setDraft(DEFAULT_SETTINGS)}>{t("settings.restoreDefaults")}</Button>
            <DialogClose>{t("settings.cancel")}</DialogClose>
            <Button type="submit" disabled={saveIntegrations.isPending} className="bg-primary text-primary-fg border-primary">
              {t("settings.save")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Choice({
  label,
  description,
  value,
  options,
  onChange,
}: {
  label: string;
  description?: string;
  value: string;
  options: readonly (readonly [string, string])[];
  onChange: (value: string | null) => void;
}) {
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <SegmentedControl value={value} onValueChange={onChange} className="w-full [&>button]:flex-1">
        <SegmentedControlIndicator />
        {options.map(([optionValue, optionLabel]) => (
          <SegmentedControlItem key={optionValue} value={optionValue}>{optionLabel}</SegmentedControlItem>
        ))}
      </SegmentedControl>
      {description && <FieldDescription>{description}</FieldDescription>}
    </Field>
  );
}

// Indigo é nome próprio, igual nos dois idiomas.
const PRESET_LABEL: Record<(typeof PRESETS)[number], string | null> = {
  graphite: "settings.graphite",
  indigo: null,
  slate: "settings.slate",
  sand: "settings.sand",
  paper: "settings.paper",
  mist: "settings.mist",
  dusk: "settings.dusk",
  olive: "settings.olive",
  orchid: "settings.orchid",
  clay: "settings.clay",
  anime: "settings.anime",
  glass: "settings.glass",
  glass3d: "settings.glass3d",
  contrast: "settings.highContrast",
};

// Miniatura com as cores do tema: `data-av-preview` aplica os tokens do tema só neste elemento.
function ThemePreview({ preset }: { preset: string }) {
  return (
    <span
      aria-hidden="true"
      data-av-preview={preset}
      className="border-line bg-bg flex h-12 items-end gap-1.5 rounded-sm border p-1.5"
    >
      <span className="border-line flex h-full flex-1 flex-col justify-center gap-1 rounded-xs border bg-[var(--av-surface,var(--ui-background))] px-1.5">
        <span className="bg-fg h-1 w-3/4 rounded-pill" />
        <span className="bg-muted-fg h-1 w-1/2 rounded-pill" />
      </span>
      <span className="size-3 shrink-0 rounded-pill bg-[var(--av-preset-primary)]" />
    </span>
  );
}

function Toggle({
  label,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label data-slot="label" className="flex items-center gap-2 text-sm">
      <Checkbox checked={checked} disabled={disabled} onCheckedChange={(v) => onChange(v === true)}>
        <CheckboxIndicator>
          <CheckIcon aria-hidden="true" />
        </CheckboxIndicator>
      </Checkbox>
      {label}
    </label>
  );
}

/** Somente leitura: como o daemon está rodando e quais CLIs ele encontra. */
function SystemPanel({ active }: { active: boolean }) {
  const { t } = useTranslation();
  const system = useSystem(active);
  const health = useHealth(active).data;
  const usage = usageParts(t, useResourceUsage(active).data?.daemon);
  const agents = useAgents().data ?? [];
  const info = system.data;
  const offline = system.isError;
  const limits = info?.limits;

  return (
    <>
      <p className="text-muted-fg text-sm">{t("settings.system.description")}</p>
      <section aria-labelledby="settings-system-daemon" className="flex flex-col gap-2">
        <h3 id="settings-system-daemon" className="text-sm font-medium">{t("settings.system.daemon")}</h3>
        <dl className="border-line grid grid-cols-[fit-content(14rem)_minmax(0,1fr)] gap-x-4 gap-y-2 rounded-lg border p-3 text-sm">
          <Row label={t("settings.system.status")}>
            <span className={cx("inline-flex items-center gap-1.5", offline ? "text-failed" : !info && "text-muted-fg")}>
              <span
                aria-hidden
                className={cx(
                  "size-2 rounded-pill",
                  offline ? "bg-failed" : info ? "bg-completed" : "bg-queued animate-pulse",
                )}
              />
              {t(offline ? "router.offline" : info ? "router.online" : "router.connecting")}
            </span>
          </Row>
          <Row label={t("settings.system.address")} mono>{info?.addr ?? DAEMON_ADDR}</Row>
          {info && (
            <>
              <Row label={t("settings.system.version")} mono>{info.version}</Row>
              <Row label={t("settings.system.process")} mono>
                {info.executable ?? "—"} · PID {info.pid}
              </Row>
              <Row label={t("settings.system.startedAt")}>{dateTime(info.started_at)}</Row>
              {health?.tasks && (
                <Row label={t("settings.system.activeTasks")}>
                  {t("settings.system.activeTasksValue", { running: health.tasks.running, queued: health.tasks.queued })}
                </Row>
              )}
              {usage.length > 0 && <Row label={t("settings.system.usage")}>{usage.join(" · ")}</Row>}
              {health?.db_bytes != null && <Row label={t("settings.system.dbSize")}>{bytes(health.db_bytes)}</Row>}
              {health?.subscribers != null && <Row label={t("settings.system.subscribers")}>{health.subscribers}</Row>}
              {health?.bus_lagged != null && (
                <Row label={t("settings.system.busLagged")}>
                  <span className={cx(health.bus_lagged > 0 && "text-failed")}>{health.bus_lagged}</span>
                </Row>
              )}
              <Row label={t("settings.system.database")} mono>{info.db_path}</Row>
              <Row label={t("settings.system.worktrees")} mono>{info.worktrees}</Row>
            </>
          )}
        </dl>
      </section>

      {info && limits && (
        <section aria-labelledby="settings-system-orchestration" className="flex flex-col gap-2">
          <h3 id="settings-system-orchestration" className="text-sm font-medium">
            {t("settings.system.orchestration")}
          </h3>
          <dl className="border-line grid grid-cols-[fit-content(14rem)_minmax(0,1fr)] gap-x-4 gap-y-2 rounded-lg border p-3 text-sm">
            <Row label={t("settings.system.mcp")} mono>{info.mcp_url ?? t("settings.system.mcpOff")}</Row>
            <Row label={t("settings.system.maxDepth")}>{limits.max_depth}</Row>
            <Row label={t("settings.system.maxActive")}>{limits.max_active}</Row>
            <Row label={t("settings.system.maxCost")}>
              {limits.max_cost != null ? cost(limits.max_cost) : t("settings.system.noLimit")}
            </Row>
            <Row label={t("settings.system.maxDailyCost")}>
              {limits.max_daily_cost != null
                ? t("settings.system.dailySpent", { spent: money(info.spent_last_day ?? 0), max: money(limits.max_daily_cost) })
                : t("settings.system.noLimit")}
            </Row>
            <Row label={t("settings.system.editor")} mono>{info.editor ?? "code"}</Row>
            <Row label={t("settings.system.autoPrune")}>
              {limits.prune_days ? t("settings.system.autoPruneDays", { count: limits.prune_days }) : t("settings.system.off")}
            </Row>
            <Row label={t("settings.system.retryDelay")}>
              {t("settings.system.seconds", { count: limits.retry_delay_secs ?? 10 })}
            </Row>
            <Row label={t("settings.system.maxRunning")}>
              {limits.max_running != null ? limits.max_running : t("settings.system.noLimit")}
            </Row>
            <Row label={t("settings.system.resumeInterrupted")}>
              {t(limits.resume_interrupted ? "settings.system.yes" : "settings.system.no")}
            </Row>
            {info.session_scan_secs != null && (
              <Row label={t("settings.system.sessionScan")}>
                {info.session_scan_secs > 0
                  ? t("settings.system.sessionScanEvery", { count: info.session_scan_secs })
                  : t("settings.system.off")}
              </Row>
            )}
            {info.session_watch_secs != null && (
              <Row label={t("settings.system.sessionWatch")}>
                {info.session_watch_secs > 0
                  ? t("settings.system.sessionScanEvery", { count: info.session_watch_secs })
                  : t("settings.system.off")}
              </Row>
            )}
            {info.service_stop_secs != null && (
              <Row label={t("settings.system.serviceStop")}>
                {t("settings.system.serviceStopSeconds", { count: info.service_stop_secs })}
              </Row>
            )}
            {info.service_health_secs != null && (
              <Row label={t("settings.system.serviceHealth")}>
                {t("settings.system.sessionScanEvery", { count: info.service_health_secs })}
              </Row>
            )}
            {info.jdk_dirs != null && (
              <Row label={t("settings.system.jdkDirs")}>
                {info.jdk_dirs.length > 0 ? (
                  <span className="flex flex-col font-mono text-xs">
                    {info.jdk_dirs.map((dir) => <span key={dir} className="break-all">{dir}</span>)}
                  </span>
                ) : (
                  t("settings.system.jdkDirsDefault")
                )}
              </Row>
            )}
            {limits.github_status_secs != null && (
              <Row label={t("settings.system.githubStatusCache")}>
                {limits.github_status_secs > 0
                  ? t("settings.system.githubStatusCacheSeconds", { count: limits.github_status_secs })
                  : t("settings.system.off")}
              </Row>
            )}
            {info.claude_homes && info.claude_homes.length > 0 && (
              <Row label={t("settings.system.claudeHomes")}>
                <span className="flex flex-col font-mono text-xs">
                  {info.claude_homes.map((home) => <span key={home} className="break-all">{home}</span>)}
                </span>
              </Row>
            )}
            {info.limits_dir && (
              <Row label={t("settings.system.limitsDir")}>
                <span className="font-mono text-xs break-all">{info.limits_dir}</span>
              </Row>
            )}
          </dl>
        </section>
      )}

      {agents.length > 0 && (
        <section aria-labelledby="settings-system-agents" className="flex flex-col gap-2">
          <h3 id="settings-system-agents" className="text-sm font-medium">{t("settings.system.agents")}</h3>
          <ul aria-labelledby="settings-system-agents" className="border-line flex flex-col gap-2 rounded-lg border p-3 text-sm">
            {agents.map((agent) => (
              <li key={agent.kind} className="flex min-w-0 items-center gap-3">
                <AgentChip agent={agent.kind} />
                {agent.available ? (
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <code className="min-w-0 truncate font-mono text-xs" title={agent.path ?? undefined}>{agent.path}</code>
                    <AgentVersion kind={agent.kind} active={active} />
                  </span>
                ) : (
                  <span className="text-failed">{t("settings.system.agentMissing", { binary: agent.binary })}</span>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {info?.formats && <FormatsSection formats={info.formats} />}

      {info && <ToolsSection active={active} />}
    </>
  );
}

/** Linhas de log das CLIs que nenhum parser reconheceu: sinal de que a CLI mudou o formato. */
function FormatsSection({ formats }: { formats: FormatStats[] }) {
  const { t } = useTranslation();
  return (
    <section aria-labelledby="settings-system-formats" className="flex flex-col gap-2">
      <h3 id="settings-system-formats" className="text-sm font-medium">{t("settings.system.formats")}</h3>
      <p className="text-muted-fg text-xs">{t("settings.system.formatsHint")}</p>
      {formats.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("settings.system.formatsEmpty")}</p>
      ) : (
        <ul aria-labelledby="settings-system-formats" className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
          {formats.map((f) => (
            <li key={`${f.agent}-${f.source}`} className="flex min-w-0 items-start gap-3">
              <AgentChip agent={f.agent} />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span>
                  <span className="font-medium">{t(f.source === "stream" ? "settings.system.formatStream" : "settings.system.formatSession")}</span>
                  {" · "}
                  <span className={cx(f.unknown_lines > 0 ? "text-failed" : "text-muted-fg")}>
                    {t("settings.system.formatUnknown", { unknown: count(f.unknown_lines), lines: count(f.lines) })}
                  </span>
                </span>
                {f.unknown_types.length > 0 && (
                  <span className="text-muted-fg flex flex-wrap gap-x-3 gap-y-0.5 text-xs">
                    {f.unknown_types.map((u) => (
                      <code key={u.name} className="font-mono">
                        {t("settings.system.formatType", { name: u.name, count: count(u.count) })}
                      </code>
                    ))}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** `gh`, `az` e o editor como o daemon os enxerga: instalados, versão e login. */
function ToolsSection({ active }: { active: boolean }) {
  const { t } = useTranslation();
  const tools = useSystemTools(active);
  const checking = tools.isFetching;
  return (
    <section aria-labelledby="settings-system-tools" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 id="settings-system-tools" className="text-sm font-medium">{t("settings.system.tools")}</h3>
        <Button
          disabled={checking}
          onClick={() => void tools.refetch()}
          className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
        >
          <RefreshCwIcon aria-hidden className={cx("size-3", checking && "animate-spin")} />
          {t("settings.system.toolsRecheck")}
        </Button>
      </div>
      {tools.isPending ? (
        <p className="text-muted-fg text-sm">{t("settings.system.toolsChecking")}</p>
      ) : tools.isError ? (
        <p className="text-failed text-sm">{t("settings.system.toolsError", { error: tools.error.message })}</p>
      ) : (
        <ul aria-labelledby="settings-system-tools" className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
          {tools.data.integrations.map((tool) => (
            <li key={tool.provider} className="flex min-w-0 items-start gap-3">
              <ToolState ok={!!tool.path && !tool.error && (tool.provider !== "azure_devops" || !!tool.extension)} missing={!tool.path} />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="font-medium">
                  {t(tool.provider === "github" ? "settings.system.toolGithub" : "settings.system.toolAzure")}{" "}
                  <code className="text-muted-fg font-mono text-xs">{tool.binary}</code>
                </span>
                {!tool.path ? (
                  <span className="text-failed">{t("settings.system.agentMissing", { binary: tool.binary })}</span>
                ) : (
                  <>
                    <code className="min-w-0 truncate font-mono text-xs" title={tool.path}>{tool.path}</code>
                    <span className="text-muted-fg text-xs">
                      {tool.version ? t("settings.system.versionOf", { version: tool.version }) : t("settings.system.versionUnknown")}
                    </span>
                    {tool.account ? (
                      <span className="text-xs">{t("settings.system.loggedAs", { account: tool.account })}</span>
                    ) : (
                      <span className="text-failed min-w-0 break-words text-xs">
                        {t("settings.system.notLogged", { error: tool.error ?? t("settings.system.noAccount") })}
                      </span>
                    )}
                    {tool.provider === "azure_devops" && (
                      tool.extension ? (
                        <span className="text-muted-fg text-xs">{t("settings.system.azExtension", { version: tool.extension })}</span>
                      ) : (
                        <span className="text-failed text-xs">{t("settings.system.azExtensionMissing")}</span>
                      )
                    )}
                  </>
                )}
              </span>
            </li>
          ))}
          <li className="flex min-w-0 items-start gap-3">
            <ToolState ok={!!tools.data.editor.path} missing={!tools.data.editor.path} />
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="font-medium">
                {t("settings.system.toolEditor")}{" "}
                <code className="text-muted-fg font-mono text-xs">{tools.data.editor.command}</code>
              </span>
              {tools.data.editor.path ? (
                <code className="min-w-0 truncate font-mono text-xs" title={tools.data.editor.path}>{tools.data.editor.path}</code>
              ) : (
                <span className="text-failed">{t("settings.system.editorMissing")}</span>
              )}
            </span>
          </li>
        </ul>
      )}
    </section>
  );
}

function ToolState({ ok, missing }: { ok: boolean; missing: boolean }) {
  const { t } = useTranslation();
  const label = t(ok ? "settings.system.toolOk" : missing ? "settings.system.toolMissing" : "settings.system.toolProblem");
  return (
    <span role="img" aria-label={label} title={label} className="mt-1.5 flex">
      <span aria-hidden className={cx("size-2 rounded-pill", ok ? "bg-completed" : "bg-failed")} />
    </span>
  );
}

function AgentVersion({ kind, active }: { kind: AgentKind; active: boolean }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const version = useAgentVersion(kind, active);
  const [checking, setChecking] = useState(false);
  const recheck = async () => {
    setChecking(true);
    // Erro fica no estado da consulta e aparece abaixo; aqui não há o que tratar.
    await qc
      .fetchQuery({ queryKey: ["agent-version", kind], queryFn: () => api.agentVersion(kind, true), staleTime: 0 })
      .catch(() => {});
    setChecking(false);
  };
  return (
    <span className="flex items-center gap-2 text-xs">
      {version.isPending || checking ? (
        <span className="text-muted-fg">{t("settings.system.versionChecking")}</span>
      ) : version.isError ? (
        <span className="text-failed min-w-0 break-words">{t("settings.system.versionError", { error: version.error.message })}</span>
      ) : (
        <span className="text-muted-fg">{t("settings.system.versionOf", { version: version.data.version })}</span>
      )}
      <Button
        aria-label={t("settings.system.versionRecheck", { agent: AGENT_LABEL[kind] })}
        title={t("settings.system.versionRecheck", { agent: AGENT_LABEL[kind] })}
        disabled={checking}
        onClick={() => void recheck()}
        className="text-muted-fg h-auto border-transparent bg-transparent p-0.5 shadow-none"
      >
        <RefreshCwIcon aria-hidden className="size-3" />
      </Button>
    </span>
  );
}

function Row({ label, mono, children }: { label: string; mono?: boolean; children: React.ReactNode }) {
  return (
    <>
      <dt className="text-muted-fg">{label}</dt>
      <dd className={cx("min-w-0", mono ? "font-mono text-xs leading-5 break-all" : "break-words")}>{children}</dd>
    </>
  );
}
