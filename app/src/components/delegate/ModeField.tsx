import { useTranslation } from "react-i18next";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { isDelegateMode, modeUnavailable, type DelegateMode, type ModePresets } from "@/lib/delegate-modes";

/** O modo do pedido (derivado dos campos), o que ele faz e por que algum não pode ser escolhido. */
export function ModeField({ mode, modes, presets, canIsolate, onChange }: {
  /** `null`: os campos não batem com nenhum modo. */
  mode: DelegateMode | null;
  modes: readonly DelegateMode[];
  presets: ModePresets;
  canIsolate: boolean;
  onChange: (mode: DelegateMode) => void;
}) {
  const { t } = useTranslation();
  const shown = mode && modes.includes(mode) ? mode : null;
  const items = modes.map((id) => ({ id, reason: modeUnavailable(id, presets, canIsolate) }));
  const reasons = [...new Set(items.flatMap((item) => (item.reason ? [item.reason] : [])))];
  return (
    <FieldSet>
      <FieldLegend>{t("delegate.mode")}</FieldLegend>
      <SegmentedControl aria-label={t("delegate.mode")} value={shown} className="w-full"
        onValueChange={(value) => isDelegateMode(value) && onChange(value)}>
        <SegmentedControlIndicator />
        {items.map(({ id, reason }) => (
          <SegmentedControlItem key={id} value={id} disabled={reason != null} className="min-w-0 flex-1">
            {t(`delegate.mode.${id}`)}
          </SegmentedControlItem>
        ))}
      </SegmentedControl>
      <FieldDescription>
        {shown
          ? t(`delegate.modeHint.${shown}`, { reviewer: presets.reviewer?.name, coordinator: presets.coordinator?.name })
          : <><strong className="text-fg font-medium">{t("delegate.mode.custom")}</strong>{" · "}{t("delegate.modeHint.custom")}</>}
      </FieldDescription>
      {reasons.map((reason) => (
        <p key={reason} className="text-muted-fg text-xs">{t(`delegate.modeUnavailable.${reason}`)}</p>
      ))}
    </FieldSet>
  );
}
