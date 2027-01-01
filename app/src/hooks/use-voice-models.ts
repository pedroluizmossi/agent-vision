import { useTranslation } from "react-i18next";
import { useProviders } from "@/lib/providers";
import { speechModels } from "@/lib/voice/recognizer";

/** As opções do ditado e o que o usuário deve saber da escolhida: para onde vai a voz dele. */
export function useVoiceModels(chosen: string) {
  const { t } = useTranslation();
  const providers = useProviders();
  const models = speechModels(providers.data ?? []);
  const model = models.find(({ value }) => value === chosen);
  const items = [{ value: "", label: t("voice.local") }, ...models.map(({ value, label }) => ({ value, label }))];
  // O plugin foi desligado ou deixou de oferecer o modelo: a escolha fica à vista, e o ditado diz o motivo.
  if (chosen && !model) items.push({ value: chosen, label: providers.data ? t("voice.modelGone", { model: chosen }) : chosen });
  const hint = !chosen ? t("settings.voiceModelDescription") : model ? t("voice.sent", { plugin: model.plugin }) : t("voice.goneHint");
  return { items, hint, model };
}
