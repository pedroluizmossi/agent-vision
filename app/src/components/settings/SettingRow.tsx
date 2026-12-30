import type { ReactNode } from "react";
import { NumericPreference, PreferenceHelp } from "./PreferenceControls";
import { useTranslation } from "react-i18next";
import { RotateCcwIcon, TriangleAlertIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { CUSTOM_SETTINGS, InlineField } from "@/components/settings/custom";
import { cx } from "@/lib/cx";
import { choiceControl, findSetting, isModified, resetPatch, type SettingDef } from "@/lib/settings-registry";
import type { UserSettings } from "@/lib/user-settings";

type Update = (patch: Partial<UserSettings>) => void;

/**
 * Uma linha das Configurações: o controle da entrada do registro (`settings-registry.ts`) e o botão de
 * voltar ao padrão. O assistente de configuração usa as mesmas linhas, sem copiar opções.
 */
export function SettingRow({ def, settings, update, onInspect }: {
  def: SettingDef;
  settings: UserSettings;
  update: Update;
  onInspect?: (def: SettingDef) => void;
}) {
  const { t } = useTranslation();
  const label = t(def.label);
  const description = def.description ? t(def.description) : undefined;
  const disabled = def.disabledWhen?.(settings) ?? false;
  const modified = isModified(def, settings);
  const stacked = def.kind === "custom" && def.layout === "stacked";
  const reset = modified ? (
    <Button
      aria-label={t("settings.reset", { label })}
      title={t("settings.reset", { label })}
      onClick={() => update(resetPatch([def]))}
      className="text-muted-fg -my-1 h-auto border-transparent bg-transparent p-1 shadow-none"
    >
      <RotateCcwIcon aria-hidden className="size-3.5" />
    </Button>
  ) : null;
  const meta = (def.id === "autonomy" || reset) ? (
    <>
      {def.id === "autonomy" && <PreferenceHelp label={label} description={t(`delegate.autonomyHint.${settings.autonomy}`)} />}
      {reset}
    </>
  ) : undefined;
  return (
    <div
      data-setting={def.id}
      onMouseEnter={onInspect ? () => onInspect(def) : undefined}
      onFocusCapture={onInspect ? () => onInspect(def) : undefined}
      className={cx(
        modified ? "border-s-primary" : "border-s-transparent",
        onInspect && "hover:bg-muted/35",
        "flex gap-2 border-s-2 px-3 py-3 transition-colors duration-500 data-highlight:bg-primary/10",
        stacked ? "items-start" : "items-center",
      )}
    >
      <div className="min-w-0 flex-1">
        <SettingControl def={def} settings={settings} update={update} label={label} description={description} disabled={disabled} meta={stacked ? undefined : meta} />
      </div>
      {stacked && reset && <div className="flex shrink-0 items-center pt-0.5">{reset}</div>}
    </div>
  );
}

function SettingControl({ def, settings, update, label, description, disabled, meta }: {
  def: SettingDef;
  settings: UserSettings;
  update: Update;
  label: string;
  description?: string;
  disabled: boolean;
  meta?: ReactNode;
}) {
  const { t } = useTranslation();
  if (def.kind === "switch") {
    return (
      <InlineField label={label} description={description} disabled={disabled} inline meta={meta}>
        <Switch checked={settings[def.key]} disabled={disabled} onCheckedChange={(checked) => update({ [def.key]: checked })}>
          <SwitchThumb />
        </Switch>
      </InlineField>
    );
  }
  if (def.kind === "choice") {
    const options = def.options(t);
    const apply = (value: unknown) => {
      const patch = typeof value === "string" ? def.set(value) : null;
      if (patch) update(patch);
    };
    const warning = def.warning?.(settings);
    return (
      <>
      <InlineField label={label} description={description} disabled={disabled} meta={meta}>
        {def.control === "slider" ? (
          <NumericPreference label={label} min={Number(options[0]![0])} max={Number(options.at(-1)![0])}
            value={Number(def.get(settings))} onChange={(value) => apply(String(value))} />
        ) : choiceControl(def, options.length) === "segmented" ? (
          <SegmentedControl value={def.get(settings)} onValueChange={apply}>
            <SegmentedControlIndicator />
            {options.map(([value, text]) => (
              <SegmentedControlItem key={value} value={value}>{text}</SegmentedControlItem>
            ))}
          </SegmentedControl>
        ) : (
          <Select value={def.get(settings)} onValueChange={apply} items={options.map(([value, text]) => ({ value, label: text }))}>
            <SelectTrigger className="w-44 justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {options.map(([value, text]) => <SelectItem key={value} value={value}>{text}</SelectItem>)}
            </SelectContent>
          </Select>
        )}
      </InlineField>
      {warning && (
        <p role="note" className="text-cancelled mt-1.5 flex items-center gap-1.5 text-xs">
          <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" />
          {t(warning)}
        </p>
      )}
      </>
    );
  }
  if (def.kind === "custom") {
    const Custom = CUSTOM_SETTINGS[def.id];
    return Custom ? <Custom settings={settings} update={update} disabled={disabled} label={label} description={description} meta={meta} /> : null;
  }
  return null;
}

/** As linhas de algumas entradas do registro, num bloco com borda (o assistente de configuração). */
export function SettingRows({ ids, settings, update, label }: {
  ids: readonly string[];
  settings: UserSettings;
  update: Update;
  label?: string;
}) {
  return (
    <div role={label ? "group" : undefined} aria-label={label} className="border-line divide-line flex flex-col divide-y rounded-lg border">
      {ids.map((id) => {
        const def = findSetting(id);
        return def ? <SettingRow key={id} def={def} settings={settings} update={update} /> : null;
      })}
    </div>
  );
}
