import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { SettingsIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { AGENT_LABEL, isAgentKind } from "@/api";
import {
  ACCENTS,
  ACTIVITY_INDICATORS,
  SESSION_ACTIVITY,
  CODE_FONT_SIZES,
  DEFAULT_SETTINGS,
  DENSITIES,
  FONT_SIZES,
  isOneOf,
  MOTIONS,
  PRESETS,
  RADII,
  THEMES,
  type UserSettings,
} from "@/lib/user-settings";

const TABS = ["general", "appearance", "sidebar", "tasks"] as const;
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

  useEffect(() => onPreview(open ? draft : null), [open, draft, onPreview]);

  const set = <K extends keyof UserSettings>(key: K, value: UserSettings[K]) =>
    setDraft((current) => ({ ...current, [key]: value }));

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setDraft(settings);
        setSaveFailed(false);
      }
      setOpen(next);
    }}>
      <DialogTrigger aria-label={t("settings.title")} title={t("settings.title")}>
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="flex h-[min(53rem,calc(100dvh-2rem))] w-[min(44rem,calc(100vw-2rem))] flex-col overflow-hidden">
        <form className="flex min-h-0 flex-1 flex-col gap-5" onSubmit={(event) => {
          event.preventDefault();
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
            </TabsPanel>

            <TabsPanel value="appearance" className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-y-contain pe-1">
              <p className="text-muted-fg text-sm">{t("settings.preview")}</p>
              <Choice
                label={t("settings.mode")}
                value={draft.theme}
                options={[["system", t("settings.system")], ["light", t("settings.light")], ["dark", t("settings.dark")]]}
                onChange={(v) => isOneOf(THEMES, v) && set("theme", v)}
              />
              <Choice
                label={t("settings.theme")}
                value={draft.preset}
                options={[["graphite", t("settings.graphite")], ["indigo", "Indigo"], ["contrast", t("settings.highContrast")]]}
                onChange={(v) => isOneOf(PRESETS, v) && set("preset", v)}
              />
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
                      <span aria-hidden="true" data-av-swatch={accent} className="size-3 shrink-0 rounded-full" />
                      {t(`settings.accent.${accent}`)}
                    </label>
                  ))}
                </RadioGroup>
              </Field>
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
                label={t("settings.reduceMotion")}
                value={draft.reduceMotion}
                options={[["system", t("settings.followSystem")], ["always", t("settings.always")], ["never", t("settings.never")]]}
                onChange={(v) => isOneOf(MOTIONS, v) && set("reduceMotion", v)}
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
              <Choice
                label={t("settings.defaultAutonomy")}
                description={t("settings.autonomyDescription")}
                value={draft.autonomy}
                options={[["read_only", t("settings.readOnly")], ["edit", t("settings.edit")]]}
                onChange={(v) => (v === "read_only" || v === "edit") && set("autonomy", v)}
              />
              <Choice
                label={t("settings.notifications")}
                description={t("settings.notificationsDescription")}
                value={draft.notifications ? "on" : "off"}
                options={[["on", t("settings.notificationsOn")], ["off", t("settings.notificationsOff")]]}
                onChange={(v) => v && set("notifications", v === "on")}
              />
            </TabsPanel>
          </Tabs>

          {saveFailed && <p role="alert" className="text-failed text-sm">{t("settings.saveError")}</p>}
          <div className="border-line flex shrink-0 flex-wrap justify-end gap-2 border-t pt-4">
            <Button onClick={() => setDraft(DEFAULT_SETTINGS)}>{t("settings.restoreDefaults")}</Button>
            <DialogClose>{t("settings.cancel")}</DialogClose>
            <Button type="submit" className="bg-primary text-primary-fg border-primary">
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
