import { useState } from "react";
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
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { AGENT_LABEL, isAgentKind } from "@/api";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

export function SettingsDialog({
  settings,
  onSave,
}: {
  settings: UserSettings;
  onSave: (next: UserSettings) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(settings);
  const [saveFailed, setSaveFailed] = useState(false);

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
      <DialogContent className="max-h-[calc(100dvh-2rem)] w-[min(36rem,calc(100vw-2rem))] overflow-y-auto">
        <form className="flex flex-col gap-5" onSubmit={(event) => {
          event.preventDefault();
          try {
            onSave(draft);
            setOpen(false);
          } catch {
            setSaveFailed(true);
          }
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle>{t("settings.title")}</DialogTitle>
            <DialogDescription>{t("settings.description")}</DialogDescription>
          </div>

          <Field>
            <FieldLabel>{t("settings.theme")}</FieldLabel>
            <SegmentedControl value={draft.theme} onValueChange={(theme) => {
              if (theme === "system" || theme === "light" || theme === "dark") {
                setDraft((current) => ({ ...current, theme }));
              }
            }} className="w-full [&>button]:flex-1">
              <SegmentedControlIndicator />
              <SegmentedControlItem value="system">{t("settings.system")}</SegmentedControlItem>
              <SegmentedControlItem value="light">{t("settings.light")}</SegmentedControlItem>
              <SegmentedControlItem value="dark">{t("settings.dark")}</SegmentedControlItem>
            </SegmentedControl>
          </Field>

          <Field>
            <FieldLabel>{t("settings.language")}</FieldLabel>
            <SegmentedControl value={draft.language} onValueChange={(language) => {
              if (language === "en" || language === "pt-BR" || language === "system") {
                setDraft((current) => ({ ...current, language }));
              }
            }} className="w-full [&>button]:flex-1">
              <SegmentedControlIndicator />
              <SegmentedControlItem value="en">{t("settings.english")}</SegmentedControlItem>
              <SegmentedControlItem value="pt-BR">{t("settings.portuguese")}</SegmentedControlItem>
              <SegmentedControlItem value="system">{t("settings.system")}</SegmentedControlItem>
            </SegmentedControl>
          </Field>

          <div className="border-line flex flex-col gap-4 border-t pt-4">
            <div>
              <h3 className="font-semibold">{t("settings.newTasks")}</h3>
              <p className="text-muted-fg text-sm">{t("settings.taskDefaults")}</p>
            </div>
            <Field>
              <FieldLabel>{t("settings.defaultAgent")}</FieldLabel>
              <SegmentedControl value={draft.agent} onValueChange={(agent) => {
                if (isAgentKind(agent)) {
                  setDraft((current) => ({ ...current, agent }));
                }
              }} className="w-full [&>button]:flex-1">
                <SegmentedControlIndicator />
                {Object.entries(AGENT_LABEL).map(([value, label]) => (
                  <SegmentedControlItem key={value} value={value}>{label}</SegmentedControlItem>
                ))}
              </SegmentedControl>
            </Field>
            <Field>
              <FieldLabel>{t("settings.defaultAutonomy")}</FieldLabel>
              <SegmentedControl value={draft.autonomy} onValueChange={(autonomy) => {
                if (autonomy === "read_only" || autonomy === "edit") {
                  setDraft((current) => ({ ...current, autonomy }));
                }
              }} className="w-full [&>button]:flex-1">
                <SegmentedControlIndicator />
                <SegmentedControlItem value="read_only">{t("settings.readOnly")}</SegmentedControlItem>
                <SegmentedControlItem value="edit">{t("settings.edit")}</SegmentedControlItem>
              </SegmentedControl>
              <FieldDescription>{t("settings.autonomyDescription")}</FieldDescription>
            </Field>
          </div>

          {saveFailed && <p role="alert" className="text-failed text-sm">{t("settings.saveError")}</p>}
          <div className="flex flex-wrap justify-end gap-2">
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
