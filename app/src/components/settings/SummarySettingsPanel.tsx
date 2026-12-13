import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, api, isAgentKind, type AgentKind, type ApiCredential, type LiveNarrationModel, type SummarySettings } from "@/api";
import { CLAUDE_EFFORTS, EffortSelect, OPENAI_EFFORTS } from "@/components/settings/EffortSelect";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { joinCommand, splitCommand } from "@/lib/connections";
import { useSaveSummarySettings, useSummaryKey, useSummarySettings } from "@/lib/journal";
import { defineControl } from "@/lib/control-actions";

const presetAction = defineControl("summarySettingsPanel.preset", "contextMenu.actions");
const listModelsAction = defineControl("summarySettingsPanel.listModels", "listModels");
const saveKeyAction = defineControl("summarySettingsPanel.saveKey", "saveKey");
const deleteKeyAction = defineControl("summarySettingsPanel.deleteKey", "deleteKey");
const defaultsAction = defineControl("summarySettingsPanel.defaults", "defaults");


type Kind = SummarySettings["provider"]["kind"];
type CredKind = "none" | "stored" | "env" | "command";
const KINDS: Kind[] = ["cli", "openai", "anthropic"];
const AGENTS: AgentKind[] = ["claude_code", "codex", "omp", "agy"];
const NUMBERS = [
  { key: "max_tokens", min: 500, max: 32000 },
  { key: "timeout_secs", min: 30, max: 1800 },
  { key: "budget_tokens", min: 2000, max: 400000 },
] as const;
type NumericKey = (typeof NUMBERS)[number]["key"];

/** Atalhos da API compatível com OpenAI: só preenchem endereço, modelo e chave. */
const PRESETS = [
  { id: "local", base_url: "http://127.0.0.1:8090/v1", model: "", credential: null },
  { id: "opencode-go", base_url: "https://opencode.ai/inference/go/openai/v1", model: "", credential: { from: "stored" } as ApiCredential },
] as const;

type Draft = {
  kind: Kind;
  base_url: string;
  model: string;
  agent: AgentKind;
  cred: CredKind;
  credVar: string;
  credCommand: string;
  effort: string;
} & Record<NumericKey, string>;

function toDraft(settings: SummarySettings): Draft {
  const p = settings.provider;
  const credential = p.kind === "cli" ? null : p.credential ?? null;
  return {
    kind: p.kind,
    base_url: p.kind === "openai" ? p.base_url : "",
    model: (p.kind === "cli" ? p.model : p.model) ?? "",
    agent: p.kind === "cli" ? p.agent : "claude_code",
    cred: credential?.from ?? "none",
    credVar: credential?.from === "env" ? credential.var : "",
    credCommand: credential?.from === "command" ? joinCommand(credential.command) : "",
    max_tokens: String(settings.max_tokens),
    timeout_secs: String(settings.timeout_secs),
    budget_tokens: String(settings.budget_tokens),
    effort: settings.effort ?? "",
  };
}

function credentialOf(draft: Draft): ApiCredential | null {
  if (draft.cred === "stored") return { from: "stored" };
  if (draft.cred === "env") return { from: "env", var: draft.credVar.trim() };
  if (draft.cred === "command") return { from: "command", command: splitCommand(draft.credCommand) };
  return null;
}

function settingsOf(draft: Draft): SummarySettings {
  const numbers = { max_tokens: Number(draft.max_tokens), timeout_secs: Number(draft.timeout_secs), budget_tokens: Number(draft.budget_tokens), effort: draft.effort || null };
  const model = draft.model.trim();
  if (draft.kind === "cli") return { provider: { kind: "cli", agent: draft.agent, model: model || null }, ...numbers };
  if (draft.kind === "anthropic") return { provider: { kind: "anthropic", model, credential: credentialOf(draft) }, ...numbers };
  return { provider: { kind: "openai", base_url: draft.base_url.trim(), model, credential: credentialOf(draft) }, ...numbers };
}

function hostOf(url: string): string | null {
  try {
    return new URL(url.trim()).hostname || null;
  } catch {
    return null;
  }
}

/**
 * O modelo de resumo do diário (decisão 0014): separado do narrador. Uma CLI com o login dela, uma API
 * compatível com OpenAI (local ou OpenCode Go) ou a API da Anthropic. A chave é referência ou a chave salva.
 */
export function SummarySettingsPanel() {
  const { t: translate } = useTranslation();
  const t = (key: string, options: Record<string, unknown> = {}) => translate(`journal.config.${key}`, options);
  const saved = useSummarySettings();
  const save = useSaveSummarySettings();
  const keys = useSummaryKey();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [newKey, setNewKey] = useState("");
  const [models, setModels] = useState<LiveNarrationModel[] | null>(null);
  const [feedback, setFeedback] = useState<{ message: string; error?: boolean } | null>(null);
  const configuration = saved.data;
  if (saved.isError) return <p role="alert" className="text-failed text-sm">{t("loadError")}</p>;
  if (!configuration) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("loading")}</p>;

  const value = draft ?? toDraft(configuration.settings);
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(toDraft(configuration.settings));
  const storedKey = configuration.key ?? null;
  const keyHost = value.kind === "anthropic" ? "api.anthropic.com" : hostOf(value.base_url);
  // Sem chave própria para o host, o daemon usa a chave salva do narrador, se for do mesmo host.
  const ownKey = storedKey !== null && storedKey.host === keyHost;
  const narratorKey = !ownKey && keyHost !== null && configuration.narrator_key?.host === keyHost;
  const credentialFilled = value.cred === "none" ? value.kind !== "anthropic"
    : value.cred === "stored" ? ownKey || narratorKey
      : value.cred === "env" ? value.credVar.trim() !== "" : value.credCommand.trim() !== "";
  const numbersValid = NUMBERS.every(({ key, min, max }) => {
    const n = Number(value[key]);
    return value[key].trim() !== "" && Number.isInteger(n) && n >= min && n <= max;
  });
  const valid = numbersValid && (value.kind === "cli"
    || (value.model.trim() !== "" && credentialFilled && (value.kind === "anthropic" || value.base_url.trim() !== "")));
  const change = (patch: Partial<Draft>) => {
    setDraft({ ...value, ...patch });
    setFeedback(null);
    if ("base_url" in patch || "cred" in patch || "kind" in patch) setModels(null);
  };
  const report = async (work: () => Promise<string>) => {
    setFeedback(null);
    try {
      setFeedback({ message: await work() });
    } catch (error) {
      setFeedback({ message: error instanceof Error ? error.message : t("error"), error: true });
    }
  };

  return (
    <form className="min-w-0" onSubmit={(event) => {
      event.preventDefault();
      if (!valid) return;
      void report(async () => {
        await save.mutateAsync(settingsOf(value));
        setDraft(null);
        return t("saved");
      });
    }}>
      <PanelBlock id="journal-summary-title" title={t("title")} description={t("description")}>
        <Field>
          <FieldLabel>{t("kind")}</FieldLabel>
          <SegmentedControl aria-label={t("kind")} value={value.kind} className="w-full"
            onValueChange={(next) => KINDS.includes(next as Kind) && change({ kind: next as Kind, cred: next === "anthropic" && value.cred === "none" ? "stored" : value.cred })}>
            <SegmentedControlIndicator />
            {KINDS.map((kind) => <SegmentedControlItem key={kind} value={kind} className="flex-1">{t(`kind.${kind}`)}</SegmentedControlItem>)}
          </SegmentedControl>
          <FieldDescription>{t(`kindHint.${value.kind}`)}</FieldDescription>
        </Field>
        {value.kind === "cli" && (
          <Field>
            <FieldLabel>{t("agent")}</FieldLabel>
            <Select value={value.agent} onValueChange={(next) => isAgentKind(next) && change({ agent: next })}
              items={AGENTS.map((agent) => ({ value: agent, label: AGENT_LABEL[agent] }))}>
              <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
              <SelectContent>
                {AGENTS.map((agent) => <SelectItem key={agent} value={agent}>{AGENT_LABEL[agent]}</SelectItem>)}
              </SelectContent>
            </Select>
          </Field>
        )}
        {value.kind === "openai" && (
          <>
            <div className="flex flex-wrap gap-2">
              {PRESETS.map((preset) => (
                <Button key={preset.id} type="button" {...presetAction.button(() => change({ base_url: preset.base_url, cred: preset.credential ? "stored" : "none" }))}>
                  {t(`preset.${preset.id}`)}
                </Button>
              ))}
            </div>
            <Field>
              <FieldLabel>{t("baseUrl")}</FieldLabel>
              <Input type="url" maxLength={2048} value={value.base_url} onChange={(event) => change({ base_url: event.currentTarget.value })} />
              <FieldDescription>{t("baseUrlHint")}</FieldDescription>
            </Field>
          </>
        )}
        <Field>
          <FieldLabel>{t("model")}</FieldLabel>
          <div className="flex min-w-0 gap-2">
            <Input maxLength={256} value={value.model} onChange={(event) => change({ model: event.currentTarget.value })}
              placeholder={value.kind === "cli" ? t("modelDefault") : value.kind === "anthropic" ? "claude-haiku-5-5" : ""} className="min-w-0 flex-1" />
            {value.kind === "openai" && (
              <Button type="button"
                {...listModelsAction.button(() => void report(async () => {
                  const result = await api.summaryModels(settingsOf({ ...value, model: value.model.trim() || "x" }));
                  setModels(result.models);
                  return t("modelsListed", { count: result.models.length });
                }), { disabled: !value.base_url.trim() || !credentialFilled })}>
                {t("listModels")}
              </Button>
            )}
          </div>
        </Field>
        {models && models.length > 0 && (
          <Field>
            <FieldLabel>{t("models")}</FieldLabel>
            <Select value={models.some((m) => m.id === value.model) ? value.model : null}
              onValueChange={(id) => typeof id === "string" && change({ model: id })}
              items={models.map((m) => ({ value: m.id, label: m.name && m.name !== m.id ? `${m.name} (${m.id})` : m.id }))}>
              <SelectTrigger className="w-full justify-between"><SelectValue placeholder={t("modelsPlaceholder")} /></SelectTrigger>
              <SelectContent>
                {models.map((m) => <SelectItem key={m.id} value={m.id}>{m.name && m.name !== m.id ? `${m.name} (${m.id})` : m.id}</SelectItem>)}
              </SelectContent>
            </Select>
          </Field>
        )}
        <EffortSelect value={value.effort} options={value.kind === "openai" ? OPENAI_EFFORTS : CLAUDE_EFFORTS}
          hint={t(`effortHint.${value.kind}`)} onChange={(effort) => change({ effort: effort ?? "" })} />
        {value.kind !== "cli" && (
          <FieldSet className="flex flex-col gap-3">
            <FieldLegend>{t("credential")}</FieldLegend>
            <SegmentedControl aria-label={t("credential")} value={value.cred} className="w-full"
              onValueChange={(next) => (["none", "stored", "env", "command"] as const).includes(next as CredKind) && change({ cred: next as CredKind })}>
              <SegmentedControlIndicator />
              {value.kind === "openai" && <SegmentedControlItem value="none" className="flex-1">{t("credNone")}</SegmentedControlItem>}
              <SegmentedControlItem value="stored" className="flex-1">{t("credStored")}</SegmentedControlItem>
              <SegmentedControlItem value="env" className="flex-1">{t("credEnv")}</SegmentedControlItem>
              <SegmentedControlItem value="command" className="flex-1">{t("credCommand")}</SegmentedControlItem>
            </SegmentedControl>
            {value.cred === "stored" && (
              <Field>
                <FieldLabel>{t("keyLabel")}</FieldLabel>
                <div className="flex min-w-0 gap-2">
                  <Input type="password" autoComplete="off" spellCheck={false} value={newKey} className="min-w-0 flex-1 font-mono"
                    onChange={(event) => setNewKey(event.currentTarget.value)} />
                  <Button type="button"
                    {...saveKeyAction.button(() => void report(async () => {
                      const info = await keys.save.mutateAsync({ key: newKey, baseUrl: value.kind === "openai" ? value.base_url : undefined });
                      setNewKey("");
                      return t("keySaved", { host: info.host });
                    }), { disabled: !newKey.trim() || !keyHost || keys.save.isPending })}>
                    {t("saveKey")}
                  </Button>
                </div>
                <FieldDescription>
                  {ownKey ? t("keyStored", { host: storedKey.host })
                    : narratorKey ? t("keyFromNarrator", { host: keyHost })
                      : storedKey ? t("keyStored", { host: storedKey.host }) : t("keyMissing")}
                </FieldDescription>
                {storedKey && keyHost && storedKey.host !== keyHost && !narratorKey && (
                  <p role="alert" className="text-failed text-sm">{t("keyOtherHost", { host: storedKey.host })}</p>
                )}
                {storedKey && (
                  <div>
                    <Button type="button" {...deleteKeyAction.button(() => void report(async () => {
                      await keys.remove.mutateAsync();
                      return t("keyDeleted");
                    }))}>{t("deleteKey")}</Button>
                  </div>
                )}
              </Field>
            )}
            {value.cred === "env" && (
              <Field>
                <FieldLabel>{t("credEnvLabel")}</FieldLabel>
                <Input value={value.credVar} onChange={(event) => change({ credVar: event.currentTarget.value })} className="font-mono" spellCheck={false}
                  placeholder={value.kind === "anthropic" ? "ANTHROPIC_API_KEY" : "OPENCODE_API_KEY"} />
              </Field>
            )}
            {value.cred === "command" && (
              <Field>
                <FieldLabel>{t("credCommandLabel")}</FieldLabel>
                <Input value={value.credCommand} onChange={(event) => change({ credCommand: event.currentTarget.value })} className="font-mono" spellCheck={false} />
              </Field>
            )}
          </FieldSet>
        )}
        <div className="grid gap-3 sm:grid-cols-3">
          {NUMBERS.map(({ key, min, max }) => (
            <Field key={key}>
              <FieldLabel>{t(key)}</FieldLabel>
              <Input type="number" required min={min} max={max} step={1} value={value[key]} onChange={(event) => change({ [key]: event.currentTarget.value })} />
              <FieldDescription>{t(`${key}Hint`)}</FieldDescription>
            </Field>
          ))}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="button" {...defaultsAction.button(() => { setDraft(toDraft(configuration.defaults)); setFeedback(null); })}>{t("defaults")}</Button>
          <Button type="submit" disabled={!valid || !dirty || save.isPending} className="bg-primary text-primary-fg border-primary">{t("save")}</Button>
        </div>
        {feedback && <p role={feedback.error ? "alert" : "status"} className={feedback.error ? "text-failed text-sm" : "text-muted-fg text-sm"}>{feedback.message}</p>}
      </PanelBlock>
    </form>
  );
}
