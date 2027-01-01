import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import type { PluginInfo, PluginSecret } from "@/api";
import { usePluginSecret } from "@/lib/plugins";

/** Os segredos que o plugin declara. O valor vai para o chaveiro, só este plugin o lê, e ele nunca volta para a tela. */
export function PluginSecrets({ plugin }: { plugin: PluginInfo }) {
  const { t } = useTranslation();
  const secrets = plugin.manifest?.secrets ?? [];
  if (secrets.length === 0) return null;
  return (
    <section aria-label={t("plugins.secrets")} className="border-line flex flex-col gap-4 border-t pt-3">
      {secrets.map((secret) => (
        <SecretRow key={secret.name} plugin={plugin.id} secret={secret} filled={!!plugin.filled_secrets?.includes(secret.name)} />
      ))}
      <p className="text-muted-fg text-xs">{t("plugins.secrets.help")}</p>
    </section>
  );
}

function SecretRow({ plugin, secret, filled }: { plugin: string; secret: PluginSecret; filled: boolean }) {
  const { t } = useTranslation();
  const change = usePluginSecret(plugin);
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);
  const run = async (next?: string) => {
    setError(null);
    try {
      await change.mutateAsync({ name: secret.name, value: next });
      setValue("");
      toast.success(t(next === undefined ? "plugins.secrets.removed" : "plugins.secrets.saved", { label: secret.label }));
    } catch (e) {
      setError(e instanceof Error && e.message ? e.message : t("plugins.configError"));
    } finally {
      change.reset();
    }
  };
  const remove = t("plugins.secrets.remove", { label: secret.label });
  return (
    <form
      aria-label={secret.label}
      className="flex flex-col gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        if (value.trim() && !change.isPending) void run(value);
      }}
    >
      <Field>
        <div className="flex flex-wrap items-baseline gap-x-2">
          <FieldLabel>{secret.label}</FieldLabel>
          {!secret.required && <span className="text-muted-fg text-xs">{t("plugins.secrets.optional")}</span>}
          {secret.url && (
            <a href={secret.url} target="_blank" rel="noreferrer" className="text-primary ml-auto text-xs underline">{t("plugins.secrets.get")}</a>
          )}
        </div>
        <div className="flex items-center gap-2">
          <Input type="password" value={value} onChange={(e) => setValue(e.currentTarget.value)} autoComplete="new-password" spellCheck={false}
            placeholder={filled ? t("plugins.secrets.replace") : undefined} className="min-w-0 flex-1" />
          <Button type="submit" disabled={!value.trim() || change.isPending} className="bg-primary text-primary-fg border-primary">
            {t("plugins.saveSettings")}
          </Button>
          {filled && (
            <Button type="button" disabled={change.isPending} onClick={() => void run()} aria-label={remove} title={remove} className="text-failed">
              <Trash2Icon aria-hidden className="size-4" />
            </Button>
          )}
        </div>
        {secret.description && <FieldDescription>{secret.description}</FieldDescription>}
      </Field>
      {filled && (
        <p className="text-muted-fg flex items-center gap-1 text-xs"><CheckIcon aria-hidden className="size-3.5" /> {t("plugins.secrets.filled")}</p>
      )}
      {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
    </form>
  );
}
