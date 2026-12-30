import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { AssistantLevel } from "@/api";
import { useAssistantSettings, useSetAssistantLevel } from "@/lib/assistant";
import { count } from "@/lib/format";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";

const LEVELS: AssistantLevel[] = ["full", "ask"];

/**
 * O nível padrão do assistente (ADR 0039): fica no daemon e vale para toda conversa que não escolheu o seu.
 * Escolher grava na hora.
 */
export function AssistantSettings() {
  const { t } = useTranslation();
  const settings = useAssistantSettings();
  const save = useSetAssistantLevel();
  if (settings.isError) return <p role="alert" className="text-failed text-sm">{settings.error.message}</p>;
  if (!settings.data) return null;
  const { level, actions_per_hour: perHour } = settings.data;
  return (
    <SettingsGroup title={t("assistant.settings.title")} description={t("assistant.settings.description")}>
      <SettingLine
        label={t("assistant.settings.level")}
        hint={t(`assistant.hint.${level}`)}
        detail={(
          <>
            {save.isError && <p role="alert" className="text-failed text-xs">{save.error.message}</p>}
            <p className="text-muted-fg text-xs">
              {perHour > 0 ? t("assistant.settings.perHour", { count: perHour, formatted: count(perHour) }) : t("assistant.settings.noCap")}
            </p>
          </>
        )}
      >
        <SegmentedControl
          aria-label={t("assistant.settings.level")}
          value={level}
          onValueChange={(value) => { if (value && value !== level) save.mutate(value as AssistantLevel); }}
          className="w-fit"
        >
          <SegmentedControlIndicator />
          {LEVELS.map((value) => (
            <SegmentedControlItem key={value} value={value} className="px-3">{t(`assistant.level.${value}`)}</SegmentedControlItem>
          ))}
        </SegmentedControl>
      </SettingLine>
    </SettingsGroup>
  );
}
