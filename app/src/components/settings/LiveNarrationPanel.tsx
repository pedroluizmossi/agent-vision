import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, type CredentialSource, type LiveNarrationSettings } from "@/api";
import { joinCommand, splitCommand } from "@/lib/connections";

const queryKey = ["live-narration-settings"] as const;
const fields = [
  { key: "temperature", min: 0, max: 2, step: 0.01 },
  { key: "max_tokens", min: 96, max: 2048, step: 1 },
  { key: "timeout_secs", min: 3, max: 60, step: 1 },
] as const;
type NumericKey = (typeof fields)[number]["key"];
type CredKind = "none" | "env" | "command";
type Draft = Omit<LiveNarrationSettings, NumericKey | "credential"> & Record<NumericKey, string> & {
  cred: CredKind;
  credVar: string;
  credCommand: string;
};

/**
 * Atalhos de provedor: só preenchem endereço, modelo e credencial do rascunho; o usuário pode mudar tudo.
 * "local" volta ao padrão do daemon.
 */
const PROVIDERS = [
  { id: "local" },
  {
    id: "opencode-go",
    base_url: "https://opencode.ai/inference/go/openai/v1",
    model: "beam-free",
    credential: { from: "env", var: "OPENCODE_API_KEY" },
  },
] as const satisfies readonly ({ id: string } & Partial<Pick<LiveNarrationSettings, "base_url" | "model" | "credential">>)[];

function toDraft(settings: LiveNarrationSettings): Draft {
  const { credential, ...rest } = settings;
  return {
    ...rest,
    temperature: String(settings.temperature),
    max_tokens: String(settings.max_tokens),
    timeout_secs: String(settings.timeout_secs),
    cred: credential?.from ?? "none",
    credVar: credential?.from === "env" ? credential.var : "",
    credCommand: credential?.from === "command" ? joinCommand(credential.command) : "",
  };
}

function credentialOf(draft: Draft): CredentialSource | null {
  if (draft.cred === "env") return { from: "env", var: draft.credVar.trim() };
  if (draft.cred === "command") return { from: "command", command: splitCommand(draft.credCommand) };
  return null;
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
  const credentialFilled = value.cred === "none"
    || (value.cred === "env" ? value.credVar.trim() !== "" : value.credCommand.trim() !== "");
  const valid = value.base_url.trim() && value.model.trim() && credentialFilled && fields.every(({ key, min, max, step }) => {
    const number = Number(value[key]);
    return value[key].trim() && number >= min && number <= max && (step !== 1 || Number.isInteger(number));
  });
  const change = (key: keyof Draft, next: string) => {
    setDraft({ ...value, [key]: next });
    setFeedback(null);
  };
  const applyProvider = (id: string) => {
    const provider = PROVIDERS.find((entry) => entry.id === id);
    if (!provider) return;
    const defaults = configuration.defaults;
    const preset = "base_url" in provider ? provider : { base_url: defaults.base_url, model: defaults.model, credential: defaults.credential ?? null };
    setDraft(toDraft({
      ...settingsOf(value),
      base_url: preset.base_url,
      model: preset.model,
      credential: preset.credential,
    }));
    setFeedback(null);
  };

  const run = async (action: "test" | "save") => {
    if (!valid || busy) return;
    const settings = settingsOf(value);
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
          <FieldLabel>{t("provider")}</FieldLabel>
          <Select
            value={null}
            onValueChange={(id) => typeof id === "string" && applyProvider(id)}
            items={PROVIDERS.map((provider) => ({ value: provider.id, label: t(`provider.${provider.id}`) }))}
          >
            <SelectTrigger className="w-full justify-between">
              <SelectValue placeholder={t("providerPlaceholder")} />
            </SelectTrigger>
            <SelectContent>
              {PROVIDERS.map((provider) => (
                <SelectItem key={provider.id} value={provider.id}>{t(`provider.${provider.id}`)}</SelectItem>
              ))}
            </SelectContent>
          </Select>
          <FieldDescription>{t("providerHint")}</FieldDescription>
        </Field>
        <Field>
          <FieldLabel>{t("baseUrl")}</FieldLabel>
          <Input type="url" required maxLength={2048} value={value.base_url} onChange={(event) => change("base_url", event.currentTarget.value)} />
          <FieldDescription>{t("baseUrlHint")}</FieldDescription>
        </Field>
        <Field>
          <FieldLabel>{t("model")}</FieldLabel>
          <Input required maxLength={256} value={value.model} onChange={(event) => change("model", event.currentTarget.value)} />
        </Field>
        <FieldSet className="flex flex-col gap-3">
          <FieldLegend>{t("credential")}</FieldLegend>
          <FieldDescription>{t("credentialHint")}</FieldDescription>
          <SegmentedControl
            aria-label={t("credential")}
            value={value.cred}
            onValueChange={(next) => (next === "none" || next === "env" || next === "command") && change("cred", next)}
            className="w-full"
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="none" className="flex-1">{t("credNone")}</SegmentedControlItem>
            <SegmentedControlItem value="env" className="flex-1">{t("credEnv")}</SegmentedControlItem>
            <SegmentedControlItem value="command" className="flex-1">{t("credCommand")}</SegmentedControlItem>
          </SegmentedControl>
          {value.cred === "env" && (
            <Field>
              <FieldLabel>{t("credEnvLabel")}</FieldLabel>
              <Input value={value.credVar} onChange={(event) => change("credVar", event.currentTarget.value)} placeholder="OPENCODE_API_KEY" className="font-mono" spellCheck={false} />
              <FieldDescription>{t("credEnvHint")}</FieldDescription>
            </Field>
          )}
          {value.cred === "command" && (
            <Field>
              <FieldLabel>{t("credCommandLabel")}</FieldLabel>
              <Input value={value.credCommand} onChange={(event) => change("credCommand", event.currentTarget.value)} placeholder="pass show opencode" className="font-mono" spellCheck={false} />
              <FieldDescription>{t("credCommandHint")}</FieldDescription>
            </Field>
          )}
        </FieldSet>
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

function settingsOf(draft: Draft): LiveNarrationSettings {
  const { cred: _cred, credVar: _credVar, credCommand: _credCommand, ...rest } = draft;
  return {
    ...rest,
    temperature: Number(draft.temperature),
    max_tokens: Number(draft.max_tokens),
    timeout_secs: Number(draft.timeout_secs),
    credential: credentialOf(draft),
  };
}
