import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { CheckIcon } from "lucide-react";
import { api, type IntegrationProvider, type PluginSettingField } from "@/api";
import { InlineField } from "@/components/settings/custom";
import { cx } from "@/lib/cx";
import { useProjects } from "@/lib/daemon";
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
  const testProvider = async (provider: IntegrationProvider) => {
    const result = await api.testProvider(provider, values);
    const found = result.account ? t("integrations.connectedAs", { account: result.account })
      : result.items == null ? t("integrations.connected") : t("integrations.itemsFound", { count: result.items });
    return result.note ? `${found} ${result.note}` : found;
  };
  const test = async (provider: IntegrationProvider) => {
    setTesting(true);
    setStatus(null);
    try {
      setStatus({ kind: "ok", text: await testProvider(provider) });
    } catch (error) {
      setStatus({ kind: "error", text: error instanceof Error ? error.message : t("connections.testError") });
    } finally {
      setTesting(false);
    }
  };
  const fields = (config.data?.schema?.fields ?? []).filter((field) => !field.project_only);
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(saved);

  // Sem nada digitado, os valores de antes não servem de base: salvar mandaria todos eles de volta.
  if (config.isError && draft === null) return <p role="alert" className="text-failed text-sm">{config.error.message}</p>;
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
        {active && provider && (
          <Button type="button" disabled={testing || save.isPending} onClick={() => void test(provider)}
            aria-label={t("integrations.testNamed", { name })}>
            {t(testing ? "integrations.testing" : "integrations.test")}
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
  if (field.type === "projects") return <ProjectsField label={label} description={description} value={strings(value)} onChange={onChange} />;
  if (field.type === "labels") return <LabelsField label={label} description={description} value={strings(value)} onChange={onChange} />;
  if (field.type === "number") return <NumberField label={label} description={description} value={value} onChange={onChange} />;
  return (
    <InlineField label={label} description={description}>
      <Input className="w-64 max-w-full" type="text" value={value == null ? "" : String(value)} onChange={(e) => onChange(e.currentTarget.value)} />
    </InlineField>
  );
}

const toNumber = (text: string) => (text.trim() === "" || Number.isNaN(Number(text)) ? null : Number(text));

/** O texto fica como foi digitado enquanto disser o mesmo número: refazê-lo do número apagaria o zero de "1.0" a caminho de "1.05". */
function NumberField({ label, description, value, onChange }: { label: string; description?: string; value: unknown; onChange: (v: unknown) => void }) {
  const [text, setText] = useState<string | null>(null);
  const typed = text !== null && toNumber(text) === (value ?? null) ? text : null;
  return (
    <InlineField label={label} description={description}>
      <Input className="w-44" type="number" value={typed ?? (value == null ? "" : String(value))}
        onChange={(e) => {
          setText(e.currentTarget.value);
          onChange(toNumber(e.currentTarget.value));
        }} />
    </InlineField>
  );
}

const strings = (value: unknown) => (Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : []);

interface ListField {
  label: string;
  description?: string;
  value: string[];
  onChange: (value: string[]) => void;
}

/** Os projetos cadastrados, para marcar. Um id que não é mais de um projeto continua na lista, senão "só este" viraria "todos". */
function ProjectsField({ label, description, value, onChange }: ListField) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const gone = value.filter((id) => !projects.some((p) => p.id === id));
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-xs font-medium">{label}</legend>
      {projects.map((project) => (
        <Check key={project.id} label={project.name} checked={value.includes(project.id)}
          onChange={(on) => onChange(on ? [...value, project.id] : value.filter((id) => id !== project.id))} />
      ))}
      {gone.length > 0 && projects.length > 0 && (
        <Check label={t("plugins.projectsGone", { count: gone.length })} checked onChange={() => onChange(value.filter((id) => !gone.includes(id)))} />
      )}
      {description && <p className="text-muted-fg text-xs">{description}</p>}
    </fieldset>
  );
}

/** Etiquetas separadas por vírgula. O texto fica como foi digitado: refazê-lo da lista comeria a vírgula e o espaço. */
function LabelsField({ label, description, value, onChange }: ListField) {
  const { t } = useTranslation();
  const [text, setText] = useState<string | null>(null);
  const parsed = (text ?? "").split(",").map((l) => l.trim()).filter(Boolean);
  // Salvo ou desfeito por fora, volta a valer a lista.
  const typed = text !== null && JSON.stringify(parsed) === JSON.stringify(value) ? text : null;
  return (
    <InlineField label={label} description={description}>
      <Input className="w-64 max-w-full" value={typed ?? value.join(", ")} placeholder={t("plugins.labelsPlaceholder")}
        onChange={(e) => {
          const next = e.currentTarget.value;
          setText(next);
          onChange(next.split(",").map((l) => l.trim()).filter(Boolean));
        }} onBlur={() => setText(null)} />
    </InlineField>
  );
}

function Check({ label, checked, onChange }: { label: string; checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <label data-slot="label" className="flex items-center gap-2 text-sm">
      <Checkbox checked={checked} onCheckedChange={(on) => onChange(on === true)}>
        <CheckboxIndicator>
          <CheckIcon aria-hidden="true" />
        </CheckboxIndicator>
      </Checkbox>
      {label}
    </label>
  );
}
