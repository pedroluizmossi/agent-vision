import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { api, type ResourceLimits } from "@/api";
import { PanelBlock } from "@/components/settings/PanelBlock";

const KEY = ["resource-limits"] as const;
const CPU = [25, 50, 60, 70, 80, 90, 100];
const MEMORY = [25, 40, 50, 60, 70, 80, 90];

/** O limite de CPU e memória (`crates/core/src/limits.rs`). O daemon confere com o systemd: rascunho com Salvar próprio. */
export function ResourceLimitsPanel() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const status = useQuery({ queryKey: KEY, queryFn: api.resourceLimits, retry: false });
  const [draft, setDraft] = useState<ResourceLimits | null>(null);
  const save = useMutation({
    mutationFn: api.saveResourceLimits,
    onSuccess: (saved) => {
      qc.setQueryData(KEY, saved);
      setDraft(null);
    },
  });
  if (!status.data) {
    return status.isError
      ? <p role="alert" className="text-failed text-sm">{status.error.message}</p>
      : <p role="status" className="text-muted-fg text-sm">{t("resourceLimits.loading")}</p>;
  }
  const { settings, supported, active } = status.data;
  const value = draft ?? settings;
  const patch = (change: Partial<ResourceLimits>) => {
    save.reset();
    setDraft({ ...value, ...change });
  };
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(settings);
  const percent = (label: string, hint: string, options: number[], current: number, onChange: (next: number) => void) => {
    // O valor salvo pela API pode não ser um dos oferecidos.
    const values = options.includes(current) ? options : [...options, current].sort((a, b) => a - b);
    const items = values.map((n) => ({ value: String(n), label: `${n}%` }));
    return (
      <Field className="flex flex-col gap-1">
        <div className="flex items-center justify-between gap-4">
          <FieldLabel>{label}</FieldLabel>
          <Select value={String(current)} items={items} onValueChange={(next) => typeof next === "string" && onChange(Number(next))}>
            <SelectTrigger className="w-28 justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
            </SelectContent>
          </Select>
        </div>
        <FieldDescription>{hint}</FieldDescription>
      </Field>
    );
  };
  return (
    <PanelBlock id="settings-resource-limits" title={t("resourceLimits.title")} description={t("resourceLimits.description")}>
      <Field className="flex-row items-center justify-between gap-4">
        <FieldLabel>{t("resourceLimits.enabled")}</FieldLabel>
        <Switch checked={value.enabled} disabled={!supported && !value.enabled} onCheckedChange={(enabled) => patch({ enabled })}>
          <SwitchThumb />
        </Switch>
      </Field>
      {!supported && <p className="text-muted-fg text-sm">{t("resourceLimits.unsupported")}</p>}
      {value.enabled && (
        <>
          {percent(t("resourceLimits.cpu"), t("resourceLimits.cpuHint"), CPU, value.cpu_percent, (cpu_percent) => patch({ cpu_percent }))}
          {percent(t("resourceLimits.memory"), t("resourceLimits.memoryHint"), MEMORY, value.memory_percent, (memory_percent) => patch({ memory_percent }))}
          <p className="text-muted-fg text-xs">{t("resourceLimits.scope")}</p>
        </>
      )}
      {(dirty || save.isError || save.isSuccess || (settings.enabled && !active)) && <div className="flex flex-wrap items-center justify-end gap-2">
        {save.isError && <p role="alert" className="text-failed me-auto text-sm">{save.error.message}</p>}
        {!dirty && !save.isError && settings.enabled && !active && (
          <p role="alert" className="text-failed me-auto text-sm">{t("resourceLimits.inactive")}</p>
        )}
        {save.isSuccess && !dirty && <p role="status" className="text-muted-fg text-sm">{t("resourceLimits.saved")}</p>}
        <Button onClick={() => save.mutate(value)} disabled={!dirty || save.isPending} className="bg-primary text-primary-fg border-primary">
          {t("resourceLimits.save")}
        </Button>
      </div>}
    </PanelBlock>
  );
}
