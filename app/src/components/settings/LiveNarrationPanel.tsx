import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, type LiveNarrationSettings } from "@/api";

const queryKey = ["live-narration-settings"] as const;
const fields = [
  { key: "temperature", min: 0, max: 2, step: 0.01 },
  { key: "max_tokens", min: 96, max: 2048, step: 1 },
  { key: "timeout_secs", min: 3, max: 60, step: 1 },
] as const;
type NumericKey = (typeof fields)[number]["key"];
type Draft = Omit<LiveNarrationSettings, NumericKey> & Record<NumericKey, string>;

function toDraft(settings: LiveNarrationSettings): Draft {
  return {
    ...settings,
    temperature: String(settings.temperature),
    max_tokens: String(settings.max_tokens),
    timeout_secs: String(settings.timeout_secs),
  };
}

export function LiveNarrationPanel() {
  const { t: translate, i18n } = useTranslation();
  const t = (key: string, options: { duration?: string } = {}) => translate(`live.narrator.config.${key}`, options);
  const client = useQueryClient();
  const saved = useQuery({ queryKey, queryFn: api.liveNarrationSettings, retry: false });
  const [draft, setDraft] = useState<Draft | null>(null);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{ message: string; error?: boolean; preview?: string } | null>(null);
  const configuration = saved.data;

  if (saved.isError) return <p role="alert" className="text-failed text-sm">{t("loadError")}</p>;
  if (!configuration) return <p role="status" className="text-muted-fg text-sm">{t("loading")}</p>;

  const value = draft ?? toDraft(configuration.settings);
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(toDraft(configuration.settings));
  const valid = value.base_url.trim() && value.model.trim() && fields.every(({ key, min, max, step }) => {
    const number = Number(value[key]);
    return value[key].trim() && number >= min && number <= max && (step !== 1 || Number.isInteger(number));
  });
  const change = (key: keyof Draft, next: string) => {
    setDraft({ ...value, [key]: next });
    setFeedback(null);
  };

  const run = async (action: "test" | "save") => {
    if (!valid || busy) return;
    const settings = {
      ...value,
      temperature: Number(value.temperature),
      max_tokens: Number(value.max_tokens),
      timeout_secs: Number(value.timeout_secs),
    };
    setBusy(true);
    setFeedback(null);
    try {
      if (action === "test") {
        const language = i18n.resolvedLanguage?.startsWith("pt") ? "pt-BR" : "en";
        const result = await api.testLiveNarrationSettings(settings, language);
        const duration = new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(result.elapsed_ms / 1000);
        setFeedback({ message: t(result.text ? "tested" : "silent", { duration }), preview: result.text ?? undefined });
      } else {
        const next = await api.saveLiveNarrationSettings(settings);
        client.setQueryData(queryKey, next);
        void client.invalidateQueries({ queryKey: ["system"] });
        setDraft(null);
        setFeedback({ message: t("saved") });
      }
    } catch (error) {
      setFeedback({ message: error instanceof Error ? error.message : t("error"), error: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={(event) => { event.preventDefault(); void run("save"); }} className="min-w-0">
      <fieldset disabled={busy} className="border-line flex min-w-0 flex-col gap-3 border-t pt-4">
        <div>
          <h3 className="text-sm font-medium">{t("title")}</h3>
          <p className="text-muted-fg text-sm">{t("description")}</p>
        </div>
        <Field>
          <FieldLabel>{t("baseUrl")}</FieldLabel>
          <Input type="url" required maxLength={2048} value={value.base_url} onChange={(event) => change("base_url", event.currentTarget.value)} />
          <FieldDescription>{t("baseUrlHint")}</FieldDescription>
        </Field>
        <Field>
          <FieldLabel>{t("model")}</FieldLabel>
          <Input required maxLength={256} value={value.model} onChange={(event) => change("model", event.currentTarget.value)} />
        </Field>
        <div className="grid gap-3 sm:grid-cols-3">
          {fields.map(({ key, min, max, step }) => (
            <Field key={key}>
              <FieldLabel>{t(key)}</FieldLabel>
              <Input type="number" required min={min} max={max} step={step} value={value[key]} onChange={(event) => change(key, event.currentTarget.value)} />
              <FieldDescription>{t(`${key}Hint`)}</FieldDescription>
            </Field>
          ))}
        </div>
        <Field>
          <FieldLabel>{t("prompt")}</FieldLabel>
          <Textarea rows={5} maxLength={4000} value={value.prompt} onChange={(event) => change("prompt", event.currentTarget.value)} />
          <FieldDescription>{t("promptHint")}</FieldDescription>
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button type="button" disabled={!valid} onClick={() => void run("test")}>{t("test")}</Button>
          <Button type="button" onClick={() => { setDraft(toDraft(configuration.defaults)); setFeedback(null); }}>{t("defaults")}</Button>
          <Button type="submit" disabled={!valid || !dirty} className="bg-primary text-primary-fg border-primary">{t("save")}</Button>
        </div>
        {feedback && (
          <div role={feedback.error ? "alert" : "status"} className={feedback.error ? "text-failed text-sm" : "text-muted-fg text-sm"}>
            <p>{feedback.message}</p>
            {feedback.preview && <p className="text-fg mt-1 break-words">{feedback.preview}</p>}
          </div>
        )}
      </fieldset>
    </form>
  );
}
