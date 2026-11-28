import { useTranslation } from "react-i18next";
import { CheckIcon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { useConnections, useSkills } from "@/lib/connections";

interface Row {
  name: string;
  detail?: string;
  gone: boolean;
  off?: boolean;
}

/**
 * Escolha de conexões ou skills por nome (preset, projeto). Um nome já escolhido que saiu do cadastro
 * continua marcado, com aviso, para o usuário tirar.
 */
function Choices({ legend, hint, empty, rows, selected, onChange, loading, error }: {
  legend: string;
  hint: string;
  empty: string;
  rows: Row[];
  selected: string[];
  onChange: (next: string[]) => void;
  loading: boolean;
  error?: string;
}) {
  const { t } = useTranslation();
  const toggle = (name: string, on: boolean) =>
    onChange(on ? [...selected.filter((s) => s !== name), name] : selected.filter((s) => s !== name));
  return (
    <FieldSet>
      <FieldLegend>{legend}</FieldLegend>
      <FieldDescription>{hint}</FieldDescription>
      {error && <p role="alert" className="text-failed text-sm">{error}</p>}
      {!loading && !error && rows.length === 0 && <p className="text-muted-fg text-sm">{empty}</p>}
      {rows.map((row) => (
        <label key={row.name} className="flex items-start gap-2 text-sm">
          <Checkbox checked={selected.includes(row.name)} onCheckedChange={(v) => toggle(row.name, v === true)} className="mt-0.5">
            <CheckboxIndicator>
              <CheckIcon aria-hidden="true" />
            </CheckboxIndicator>
          </Checkbox>
          <span className="flex min-w-0 flex-col">
            <span className="font-mono">{row.name}</span>
            {row.detail && <span className="text-muted-fg line-clamp-1 text-xs">{row.detail}</span>}
            {row.off && <span className="text-muted-fg text-xs">{t("toolChoices.off")}</span>}
            {row.gone && <span className="text-failed text-xs">{t("toolChoices.gone")}</span>}
          </span>
        </label>
      ))}
    </FieldSet>
  );
}

export function ConnectionChoices({ selected, onChange, hint, enabled = true }: {
  selected: string[];
  onChange: (next: string[]) => void;
  hint: string;
  enabled?: boolean;
}) {
  const { t } = useTranslation();
  const list = useConnections(enabled);
  const all = list.data ?? [];
  const rows: Row[] = [
    ...all.map((c) => ({ name: c.name, detail: c.description || undefined, gone: false, off: !c.enabled })),
    ...selected.filter((n) => list.isSuccess && !all.some((c) => c.name === n)).map((name) => ({ name, gone: true })),
  ];
  return (
    <Choices
      legend={t("toolChoices.connections")}
      hint={hint}
      empty={t("toolChoices.noConnections")}
      rows={rows}
      selected={selected}
      onChange={onChange}
      loading={list.isPending}
      error={list.isError ? list.error.message : undefined}
    />
  );
}

export function SkillChoices({ selected, onChange, hint, enabled = true }: {
  selected: string[];
  onChange: (next: string[]) => void;
  hint: string;
  enabled?: boolean;
}) {
  const { t } = useTranslation();
  const list = useSkills(enabled);
  const all = list.data ?? [];
  const rows: Row[] = [
    ...all.map((s) => ({ name: s.name, detail: s.description || undefined, gone: false })),
    ...selected.filter((n) => list.isSuccess && !all.some((s) => s.name === n)).map((name) => ({ name, gone: true })),
  ];
  return (
    <Choices
      legend={t("toolChoices.skills")}
      hint={hint}
      empty={t("toolChoices.noSkills")}
      rows={rows}
      selected={selected}
      onChange={onChange}
      loading={list.isPending}
      error={list.isError ? list.error.message : undefined}
    />
  );
}
