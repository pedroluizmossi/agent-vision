import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { AssistantLevel } from "@/api";
import { useAssistantSettings, useSetAssistantLevel } from "@/lib/assistant";
import { count } from "@/lib/format";
import { PanelBlock } from "@/components/settings/PanelBlock";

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
    <PanelBlock id="assistant-level-title" title={t("assistant.settings.title")} description={t("assistant.settings.description")}>
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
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
      <p className={level === "full" ? "text-blocked text-xs" : "text-muted-fg text-xs"}>{t(`assistant.hint.${level}`)}</p>
      <p className="text-muted-fg text-xs">
        {perHour > 0 ? t("assistant.settings.perHour", { count: perHour, formatted: count(perHour) }) : t("assistant.settings.noCap")}
      </p>
    </PanelBlock>
  );
}
