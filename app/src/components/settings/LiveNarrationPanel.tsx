import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, type LiveNarrationModel, type LiveNarrationSettings } from "@/api";
import { EffortSelect, OPENAI_EFFORTS } from "@/components/settings/EffortSelect";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { joinCommand, splitCommand } from "@/lib/connections";
import { defineControl } from "@/lib/control-actions";

const listModelsAction = defineControl("liveNarrationPanel.listModels", "listModels");
const saveKeyAction = defineControl("liveNarrationPanel.saveKey", "saveKey");
const deleteKeyAction = defineControl("liveNarrationPanel.deleteKey", "deleteKey");
const testAction = defineControl("liveNarrationPanel.test", "test");
const defaultsAction = defineControl("liveNarrationPanel.defaults", "defaults");


const queryKey = ["live-narration-settings"] as const;
const fields = [
  { key: "temperature", min: 0, max: 2, step: 0.01 },
  { key: "max_tokens", min: 96, max: 2048, step: 1 },
  { key: "timeout_secs", min: 3, max: 60, step: 1 },
  { key: "context_minutes", min: 0, max: 120, step: 1 },
  { key: "context_tokens", min: 1000, max: 200000, step: 1 },
] as const;
type NumericKey = (typeof fields)[number]["key"];
type CredKind = "none" | "stored" | "env" | "command";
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
    credential: { from: "stored" },
  },
] as const satisfies readonly ({ id: string } & Partial<Pick<LiveNarrationSettings, "base_url" | "model" | "credential">>)[];

function toDraft(settings: LiveNarrationSettings): Draft {
  const { credential, ...rest } = settings;
  return {
    ...rest,
    temperature: String(settings.temperature),
    max_tokens: String(settings.max_tokens),
    timeout_secs: String(settings.timeout_secs),
    context_minutes: String(settings.context_minutes),
    context_tokens: String(settings.context_tokens),
    cred: credential?.from ?? "none",
    credVar: credential?.from === "env" ? credential.var : "",
    credCommand: credential?.from === "command" ? joinCommand(credential.command) : "",
  };
}

function credentialOf(draft: Draft): LiveNarrationSettings["credential"] {
  if (draft.cred === "stored") return { from: "stored" };
  if (draft.cred === "env") return { from: "env", var: draft.credVar.trim() };
  if (draft.cred === "command") return { from: "command", command: splitCommand(draft.credCommand) };
  return null;
}

export function LiveNarrationPanel() {
  const { t: translate, i18n } = useTranslation();
  const t = (key: string, options: { duration?: string; host?: string; count?: number } = {}) => translate(`live.narrator.config.${key}`, options);
  const client = useQueryClient();
  const saved = useQuery({ queryKey, queryFn: api.liveNarrationSettings, retry: false });
  const [draft, setDraft] = useState<Draft | null>(null);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{ message: string; error?: boolean; preview?: string } | null>(null);
  const [newKey, setNewKey] = useState("");
  const [models, setModels] = useState<LiveNarrationModel[] | null>(null);
  const configuration = saved.data;

  if (saved.isError) return <p role="alert" className="text-failed text-sm">{t("loadError")}</p>;
  if (!configuration) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("loading")}</p>;

  const value = draft ?? toDraft(configuration.settings);
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(toDraft(configuration.settings));
  const storedKey = configuration.key ?? null;
  // O provedor que aparece no campo é o que bate com o endereço atual; outro endereço fica como personalizado.
  const currentProvider = PROVIDERS.find((provider) =>
    sameUrl(value.base_url, "base_url" in provider ? provider.base_url : configuration.defaults.base_url))?.id ?? null;
  const baseHost = hostOf(value.base_url);
  const credentialFilled = value.cred === "none"
    // A chave salva só vale para o host dela (o daemon não a manda para outro endereço), como no resumo.
    || (value.cred === "stored" ? storedKey !== null && storedKey.host === baseHost
      : value.cred === "env" ? value.credVar.trim() !== "" : value.credCommand.trim() !== "");
  const valid = value.base_url.trim() && value.model.trim() && credentialFilled && fields.every(({ key, min, max, step }) => {
    const number = Number(value[key]);
    return value[key].trim() && number >= min && number <= max && (step !== 1 || Number.isInteger(number));
  });
  const change = (key: keyof Draft, next: string) => {
    setDraft({ ...value, [key]: next });
    setFeedback(null);
    if (key === "base_url" || key === "cred" || key === "credVar" || key === "credCommand") setModels(null);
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
    setModels(null);
  };

  /** Uma ação de chave ou de modelos, com o mesmo estado de ocupado e o mesmo retorno das outras. */
  const act = async (work: () => Promise<string>) => {
    if (busy) return;
    setBusy(true);
    setFeedback(null);
    try {
      setFeedback({ message: await work() });
    } catch (error) {
      setFeedback({ message: error instanceof Error ? error.message : t("error"), error: true });
    } finally {
      setBusy(false);
    }
  };
  const setStoredKey = (key: { host: string } | null) =>
    client.setQueryData<typeof configuration>(queryKey, (previous) => (previous ? { ...previous, key } : previous));
  const saveKey = () => act(async () => {
    const info = await api.saveLiveNarrationKey(newKey, value.base_url);
    setNewKey("");
    setStoredKey(info);
    setModels(null);
    return t("keySaved", { host: info.host });
  });
  const deleteKey = () => act(async () => {
    await api.deleteLiveNarrationKey();
    setStoredKey(null);
    setModels(null);
    return t("keyDeleted");
  });
  const listModels = () => act(async () => {
    const result = await api.liveNarrationModels(settingsOf(value));
    setModels(result.models);
    return t("modelsListed", { count: result.models.length });
  });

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
      <PanelBlock id="live-narration-title" title={t("title")} description={t("description")}>
      <fieldset disabled={busy} className="flex min-w-0 flex-col gap-3">
        <Field>
          <FieldLabel>{t("provider")}</FieldLabel>
          <Select
            value={currentProvider}
            onValueChange={(id) => typeof id === "string" && id !== currentProvider && applyProvider(id)}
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
          <div className="flex min-w-0 gap-2">
            <Input required maxLength={256} value={value.model} onChange={(event) => change("model", event.currentTarget.value)} className="min-w-0 flex-1" />
            <Button type="button" {...listModelsAction.button(() => void listModels(), { disabled: !value.base_url.trim() || !credentialFilled })}>{t("listModels")}</Button>
          </div>
        </Field>
        {models && models.length > 0 && (
          <Field>
            <FieldLabel>{t("models")}</FieldLabel>
            <Select
              value={models.some((model) => model.id === value.model) ? value.model : null}
              onValueChange={(id) => typeof id === "string" && change("model", id)}
              items={models.map((model) => ({ value: model.id, label: modelLabel(model) }))}
            >
              <SelectTrigger className="w-full justify-between">
                <SelectValue placeholder={t("modelsPlaceholder")} />
              </SelectTrigger>
              <SelectContent>
                {models.map((model) => (
                  <SelectItem key={model.id} value={model.id}>
                    {modelLabel(model)}
                    {model.structured_output && <span className="text-muted-fg"> · {t("structured")}</span>}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <FieldDescription>{t("modelsHint")}</FieldDescription>
          </Field>
        )}
        <EffortSelect value={value.effort} options={OPENAI_EFFORTS} hint={t("effortHint")}
          onChange={(effort) => { setDraft({ ...value, effort }); setFeedback(null); }} />
        <FieldSet className="flex flex-col gap-3">
          <FieldLegend>{t("credential")}</FieldLegend>
          <FieldDescription>{t("credentialHint")}</FieldDescription>
          <SegmentedControl
            aria-label={t("credential")}
            value={value.cred}
            onValueChange={(next) => (next === "none" || next === "stored" || next === "env" || next === "command") && change("cred", next)}
            className="w-full"
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="none" className="flex-1">{t("credNone")}</SegmentedControlItem>
            <SegmentedControlItem value="stored" className="flex-1">{t("credStored")}</SegmentedControlItem>
            <SegmentedControlItem value="env" className="flex-1">{t("credEnv")}</SegmentedControlItem>
            <SegmentedControlItem value="command" className="flex-1">{t("credCommand")}</SegmentedControlItem>
          </SegmentedControl>
          {value.cred === "stored" && (
            <Field>
              <FieldLabel>{t("keyLabel")}</FieldLabel>
              <div className="flex min-w-0 gap-2">
                <Input
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  value={newKey}
                  onChange={(event) => setNewKey(event.currentTarget.value)}
                  placeholder={storedKey ? t("keyReplacePlaceholder") : t("keyPlaceholder")}
                  className="min-w-0 flex-1 font-mono"
                />
                <Button type="button" {...saveKeyAction.button(() => void saveKey(), { disabled: !newKey.trim() || !baseHost })}>{t("saveKey")}</Button>
              </div>
              <FieldDescription>
                {storedKey ? t("keyStored", { host: storedKey.host }) : t("keyMissing")}
              </FieldDescription>
              {storedKey && baseHost && storedKey.host !== baseHost && (
                <p role="alert" className="text-failed text-sm">{t("keyOtherHost", { host: storedKey.host })}</p>
              )}
              {storedKey && (
                <div>
                  <Button type="button" {...deleteKeyAction.button(() => void deleteKey())}>{t("deleteKey")}</Button>
                </div>
              )}
            </Field>
          )}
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
          <Button type="button" {...testAction.button(() => void run("test"), { disabled: !valid })}>{t("test")}</Button>
          <Button type="button" {...defaultsAction.button(() => { setDraft(toDraft(configuration.defaults)); setFeedback(null); })}>{t("defaults")}</Button>
          <Button type="submit" disabled={!valid || !dirty} className="bg-primary text-primary-fg border-primary">{t("save")}</Button>
        </div>
        {feedback && (
          <div role={feedback.error ? "alert" : "status"} className={feedback.error ? "text-failed text-sm" : "text-muted-fg text-sm"}>
            <p>{feedback.message}</p>
            {feedback.preview && <p className="text-fg mt-1 break-words">{feedback.preview}</p>}
          </div>
        )}
      </fieldset>
      </PanelBlock>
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
    context_minutes: Number(draft.context_minutes),
    context_tokens: Number(draft.context_tokens),
    credential: credentialOf(draft),
  };
}

function hostOf(url: string): string | null {
  try {
    return new URL(url.trim()).hostname.replace(/^\[|\]$/g, "") || null;
  } catch {
    return null;
  }
}

function modelLabel(model: LiveNarrationModel): string {
  return model.name && model.name !== model.id ? `${model.name} (${model.id})` : model.id;
}

function sameUrl(a: string, b: string): boolean {
  const normalize = (url: string) => url.trim().replace(/\/+$/, "").toLowerCase();
  return normalize(a) === normalize(b);
}
