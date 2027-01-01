import { useVoiceModels } from "@/hooks/use-voice-models";
import { InlineField, type CustomProps } from "./custom";
import { SearchSelect } from "./PreferenceControls";

/** Quem reconhece o ditado: o TinyASR, no computador, ou um modelo de um plugin com a capacidade `speech`. */
export function VoiceModel({ settings, update, label, disabled, meta }: CustomProps) {
  const { items, hint } = useVoiceModels(settings.voiceModel);
  return (
    <InlineField label={label} description={hint} disabled={disabled} meta={meta}>
      <SearchSelect value={settings.voiceModel} items={items} disabled={disabled} onChange={(voiceModel) => update({ voiceModel })} />
    </InlineField>
  );
}
