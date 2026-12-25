// A conta do Claude Code de um envio, em duas formas com a mesma regra (`useRunAccount`): a linha do campo de conversa e
// o campo de formulário. As duas somem quando não há o que escolher.
import { useTranslation } from "react-i18next";
import { UserRoundIcon } from "lucide-react";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { useRunAccount } from "@/lib/run-choice";
import { LineSelect } from "./ComposerLine";

type RunAccount = ReturnType<typeof useRunAccount>;

function useAccountText({ accounts, account, from, missing }: RunAccount) {
  const { t } = useTranslation();
  const items = accounts.map((a) => ({ value: a.name, label: a.label || a.name }));
  if (missing && account) items.push({ value: account, label: t("settings.claudeAccountMissing", { name: account }) });
  // De onde ela saiu, para quem estranhar a conta saber onde mudar.
  const hint = missing ? t("run.account.missing") : t(`run.account.from.${from ?? "cli"}`);
  return { items, hint };
}

export function LineAccount({ run, onChange }: { run: RunAccount; onChange: (account: string) => void }) {
  const { t } = useTranslation();
  const { items, hint } = useAccountText(run);
  if (!run.accounts.length && !run.missing) return null;
  return (
    <LineSelect
      label={t("delegate.account")}
      title={hint}
      value={run.account}
      items={items}
      icon={<UserRoundIcon aria-hidden className="size-3.5 shrink-0" />}
      tone={run.missing ? "warning" : undefined}
      onChange={onChange}
    />
  );
}

export function AccountField({ run, onChange, className }: { run: RunAccount; onChange: (account: string) => void; className?: string }) {
  const { t } = useTranslation();
  const { items, hint } = useAccountText(run);
  if (!run.accounts.length && !run.missing) return null;
  return (
    <Field className={className}>
      <FieldLabel>{t("delegate.account")}</FieldLabel>
      <Select value={run.account} items={items} onValueChange={(value) => typeof value === "string" && onChange(value)}>
        <SelectTrigger aria-label={t("delegate.account")} className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
        </SelectContent>
      </Select>
      <FieldDescription>{hint}</FieldDescription>
    </Field>
  );
}
