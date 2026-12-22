import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel, FieldDescription } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { useVault } from "@/lib/daemon/vault";
import { SecretDialog } from "./VaultPanel";

/** A escolha do segredo do cofre: os nomes que o daemon conhece, com aviso se o escolhido ainda não tem valor. */
export function VaultSecretField({ open, value, onChange }: { open: boolean; value: string; onChange: (name: string) => void }) {
  const { t } = useTranslation();
  const [creating, setCreating] = useState(false);
  const vault = useVault(open);
  const secrets = vault.data?.secrets ?? [];
  const names = [...new Set([...secrets.map((s) => s.name), ...(value ? [value] : [])])];
  const chosen = secrets.find((s) => s.name === value);
  return (
    <Field>
      <FieldLabel>{t("vault.cred.label")}</FieldLabel>
      <Select value={value || null} onValueChange={(v) => typeof v === "string" && onChange(v)} items={names.map((name) => ({ value: name, label: name }))}>
        <SelectTrigger aria-label={t("vault.cred.label")} className="w-full justify-between font-mono">
          <SelectValue placeholder={t("vault.cred.placeholder")} />
        </SelectTrigger>
        <SelectContent>
          {names.map((name) => (
            <SelectItem key={name} value={name}>{name}</SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Button type="button" disabled={!vault.data?.keyring} onClick={() => setCreating(true)}>{t("vault.new")}</Button>
      {creating && <SecretDialog name={null} onSaved={onChange} onClose={() => setCreating(false)} />}
      {vault.isError && <p role="alert">{vault.error.message}</p>}
      <FieldDescription>{t("vault.cred.hint")}</FieldDescription>
      {vault.isSuccess && names.length === 0 && <p role="note" className="text-muted-fg text-xs">{t("vault.cred.empty")}</p>}
      {value && vault.isSuccess && !chosen?.defined && <p role="note" className="text-failed text-xs">{t("vault.cred.missing", { name: value })}</p>}
    </Field>
  );
}
