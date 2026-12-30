import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { api, type ResourceLimits } from "@/api";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";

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
      <SettingLine label={label} hint={hint}>
        <Select value={String(current)} items={items} onValueChange={(next) => typeof next === "string" && onChange(Number(next))}>
          <SelectTrigger aria-label={label} className="w-28 justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>
            {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
          </SelectContent>
        </Select>
      </SettingLine>
    );
  };
  const showFooter = dirty || save.isError || save.isSuccess || (settings.enabled && !active);
  return (
    <SettingsGroup title={t("resourceLimits.title")} description={t("resourceLimits.description")}>
      <SettingLine
        inline
        label={t("resourceLimits.enabled")}
        hint={!supported ? t("resourceLimits.unsupported") : value.enabled ? t("resourceLimits.scope") : undefined}
      >
        <Switch aria-label={t("resourceLimits.enabled")} checked={value.enabled} disabled={!supported && !value.enabled} onCheckedChange={(enabled) => patch({ enabled })}>
          <SwitchThumb />
        </Switch>
      </SettingLine>
      {value.enabled && (
        <>
          {percent(t("resourceLimits.cpu"), t("resourceLimits.cpuHint"), CPU, value.cpu_percent, (cpu_percent) => patch({ cpu_percent }))}
          {percent(t("resourceLimits.memory"), t("resourceLimits.memoryHint"), MEMORY, value.memory_percent, (memory_percent) => patch({ memory_percent }))}
        </>
      )}
      {showFooter && (
        <div className="flex flex-wrap items-center justify-end gap-2 px-3 py-2.5">
          {save.isError && <p role="alert" className="text-failed me-auto text-sm">{save.error.message}</p>}
          {!dirty && !save.isError && settings.enabled && !active && (
            <p role="alert" className="text-failed me-auto text-sm">{t("resourceLimits.inactive")}</p>
          )}
          {save.isSuccess && !dirty && <p role="status" className="text-muted-fg text-sm">{t("resourceLimits.saved")}</p>}
          <Button onClick={() => save.mutate(value)} disabled={!dirty || save.isPending} className="bg-primary text-primary-fg border-primary">
            {t("resourceLimits.save")}
          </Button>
        </div>
      )}
    </SettingsGroup>
  );
}
