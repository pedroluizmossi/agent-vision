// Regras de tela do cofre: o nome que o daemon aceita (para avisar antes de enviar; o daemon confere de novo) e o
// texto de quem usa cada nome. O valor nunca passa por aqui.
import type { TFunction } from "i18next";
import type { VaultEntry, VaultUse } from "@/api";

const PART = /^[A-Za-z][A-Za-z0-9_-]{0,63}$/;

/** O nome do cofre que o daemon aceita: `^[A-Za-z][A-Za-z0-9_-]{0,63}$`, ou escopado `<fonte>/<app>/<nome>`. */
export function validVaultName(name: string): boolean {
  const parts = name.split("/");
  return (parts.length === 1 || parts.length === 3) && parts.every((part) => PART.test(part));
}

export function vaultUseLabel(t: TFunction, use: VaultUse): string {
  switch (use.kind) {
    case "service":
      return t("vault.use.service", { name: use.name });
    case "connection":
      return t("vault.use.connection", { name: use.name });
    default:
      return `${use.kind} ${use.name}`;
  }
}

/** Os nomes citados que estão sem valor (o que algo pede e o cofre não tem). */
export function missingSecrets(secrets: readonly VaultEntry[]): VaultEntry[] {
  return secrets.filter((s) => !s.defined && (!s.state || s.state === "missing") && s.used_by.length > 0);
}
