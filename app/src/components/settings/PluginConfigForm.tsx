import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { api, type IntegrationProvider, type PluginSettingField } from "@/api";
import { InlineField } from "@/components/settings/custom";
import { cx } from "@/lib/cx";
import { usePluginConfig, useSavePluginConfig } from "@/lib/plugins";

/** Formulário gerado do esquema do plugin; o daemon confere de novo ao salvar. */
export function PluginConfigForm({ id, name, active, provider }: {
  id: string;
  name: string;
  active: boolean;
  /** O provedor que o plugin atende: dá para testar a conexão com o que está na tela, antes de salvar. */
  provider?: IntegrationProvider;
}) {
  const [testing, setTesting] = useState(false);
  const { t } = useTranslation();
  const config = usePluginConfig(id, true);
  const save = useSavePluginConfig(id);
  const [draft, setDraft] = useState<Record<string, unknown> | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const saved = config.data?.values;
  const values = draft ?? saved ?? {};
  const probePlugin = async () => {
    const result = await api.probePlugin(id);
    return t(result.transport === "cli" ? "plugins.cliReady" : "plugins.serverReady");
  };
  const testProvider = async (provider: IntegrationProvider) => {
    const result = await api.testProvider(provider, values);
    if (result.account) return t("integrations.connectedAs", { account: result.account });
    return result.items == null ? t("integrations.connected") : t("integrations.itemsFound", { count: result.items });
  };
  const probe = async () => {
    setTesting(true);
    setStatus(null);
    try {
      setStatus({ kind: "ok", text: provider ? await testProvider(provider) : await probePlugin() });
    } catch (error) {
      setStatus({ kind: "error", text: error instanceof Error ? error.message : t("connections.testError") });
    } finally {
      setTesting(false);
    }
  };
  const fields = (config.data?.schema?.fields ?? []).filter((field) => id !== "ai-memory" || field.key === "transport");
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(saved);

  if (config.isError) return <p role="alert" className="text-failed text-sm">{config.error.message}</p>;
  if (!config.data) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("plugins.loading")}</p>;

  const set = (key: string, value: unknown) => {
    setDraft({ ...values, [key]: value });
    setStatus(null);
  };
  const submit = async () => {
    if (!draft) return;
    try {
      await save.mutateAsync(draft);
      setDraft(null);
      setStatus({ kind: "ok", text: t("plugins.configSaved") });
    } catch (e) {
      setStatus({ kind: "error", text: e instanceof Error ? e.message : t("plugins.configError") });
    }
  };

  return (
    <form
      aria-label={t("plugins.settingsOf", { name })}
      className="border-line flex flex-col gap-3 border-t pt-3"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      {fields.length === 0 && <p className="text-muted-fg text-sm">{t("plugins.noSettings")}</p>}
      {fields.map((field) => (
        <ConfigField key={field.key} plugin={id} field={field} value={values[field.key]} onChange={(v) => set(field.key, v)} />
      ))}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={cx("text-sm", status.kind === "error" ? "text-failed" : "text-muted-fg")}>
            {status.text}
          </p>
        )}
        {active && (provider || id === "ai-memory" || id === "code-index") && (
          <Button type="button" disabled={(dirty && !provider) || testing || save.isPending} onClick={() => void probe()}
            aria-label={provider ? t("integrations.testNamed", { name }) : undefined}>
            {provider ? t(testing ? "integrations.testing" : "integrations.test") : t("plugins.probe")}
          </Button>
        )}
        <Button type="submit" disabled={!dirty || save.isPending || testing} className="bg-primary text-primary-fg border-primary">
          {t("plugins.saveSettings")}
        </Button>
      </div>
    </form>
  );
}

/** Os textos do esquema vêm num idioma só; os dos plugins que o app conhece têm tradução (`plugins.field.<id>.<campo>`). */
function ConfigField({ plugin, field, value, onChange }: { plugin: string; field: PluginSettingField; value: unknown; onChange: (v: unknown) => void }) {
  const { t } = useTranslation();
  const text = (suffix: string, fallback: string) => t(`plugins.field.${plugin}.${field.key}${suffix}`, { defaultValue: fallback });
  const label = text("", field.label);
  const description = field.description && text(".hint", field.description);
  if (field.type === "boolean") {
    return (
      <InlineField label={label} description={description}>
        <Switch checked={value === true} onCheckedChange={(checked) => onChange(checked)}>
          <SwitchThumb />
        </Switch>
      </InlineField>
    );
  }
  if (field.type === "select") {
    const options = (field.options ?? []).map((o) => ({ ...o, label: text(`.${o.value}`, o.label) }));
    return (
      <InlineField label={label} description={description}>
        <Select
          value={typeof value === "string" ? value : null}
          onValueChange={(v) => typeof v === "string" && onChange(v)}
          items={options}
        >
          <SelectTrigger className="w-44 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}
          </SelectContent>
        </Select>
      </InlineField>
    );
  }
  const number = field.type === "number";
  return (
    <InlineField label={label} description={description}>
      <Input
        className={number ? "w-44" : "w-64 max-w-full"}
        type={number ? "number" : "text"}
        value={value == null ? "" : String(value)}
        onChange={(e) => {
          const text = e.currentTarget.value;
          if (!number) onChange(text);
          else onChange(text.trim() === "" || Number.isNaN(Number(text)) ? null : Number(text));
        }}
      />
    </InlineField>
  );
}
