import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, isAgentKind, type Project, type ProjectDefaults } from "@/api";
import { usePresets, useUpdateProject } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const saveAction = defineControl("projectDefaultsForm.save", "projectDefaults.save");


const ANY = "any";

/** Padrões que o Delegar aplica ao escolher este projeto. "Padrão" deixa valer a preferência do app. */
export function ProjectDefaultsForm({ project }: { project: Project }) {
  const { t } = useTranslation();
  const presets = usePresets().data ?? [];
  const update = useUpdateProject();
  const saved = project.defaults ?? {};
  const [draft, setDraft] = useState<ProjectDefaults>(saved);
  const [status, setStatus] = useState<string | null>(null);
  const capText = (d: ProjectDefaults | undefined) => (d?.max_daily_cost != null ? String(d.max_daily_cost) : "");
  const [cap, setCap] = useState(capText(saved));
  useEffect(() => {
    setDraft(project.defaults ?? {});
    setCap(capText(project.defaults));
  }, [project.defaults]);
  const capValue = cap.trim() === "" ? null : Number(cap.replace(",", "."));
  const capInvalid = capValue != null && !(Number.isFinite(capValue) && capValue > 0);
  const withCap = { ...draft, max_daily_cost: capInvalid ? null : capValue };
  const dirty = JSON.stringify(normalize(withCap)) !== JSON.stringify(normalize(saved));

  const choose = (label: string, value: string, options: [string, string][], onChange: (v: string) => void) => (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value} onValueChange={(v) => typeof v === "string" && onChange(v)} items={options.map(([value, label]) => ({ value, label }))}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {options.map(([v, l]) => <SelectItem key={v} value={v}>{l}</SelectItem>)}
        </SelectContent>
      </Select>
    </Field>
  );
  const save = async () => {
    setStatus(null);
    try {
      await update.mutateAsync({ id: project.id, defaults: normalize(withCap) });
      setStatus(t("projectDefaults.saved"));
    } catch (e) {
      setStatus(e instanceof Error ? e.message : t("projectDefaults.error"));
    }
  };

  return (
    <section aria-labelledby="pv-defaults" className="flex flex-col gap-2">
      <h2 id="pv-defaults" className="text-sm font-medium">{t("projectDefaults.title")}</h2>
      <p className="text-muted-fg text-xs">{t("projectDefaults.hint")}</p>
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {choose(t("projectDefaults.preset"), draft.preset_id ?? ANY,
          [[ANY, t("projectDefaults.none")], ...presets.map((p) => [p.id, p.name] as [string, string])],
          (v) => setDraft((d) => ({ ...d, preset_id: v === ANY ? null : v })))}
        {choose(t("projectDefaults.agent"), draft.agent ?? ANY,
          [[ANY, t("projectDefaults.app")], ...Object.entries(AGENT_LABEL)],
          (v) => setDraft((d) => ({ ...d, agent: isAgentKind(v) ? v : null })))}
        {choose(t("projectDefaults.autonomy"), draft.autonomy ?? ANY,
          [[ANY, t("projectDefaults.app")], ["read_only", t("delegate.autonomy.read_only")], ["edit", t("delegate.autonomy.edit")]],
          (v) => setDraft((d) => ({ ...d, autonomy: v === "read_only" || v === "edit" ? v : null })))}
        {choose(t("projectDefaults.worktree"), draft.isolated == null ? ANY : draft.isolated ? "yes" : "no",
          [[ANY, t("projectDefaults.app")], ["yes", t("projectDefaults.yes")], ["no", t("projectDefaults.no")]],
          (v) => setDraft((d) => ({ ...d, isolated: v === ANY ? null : v === "yes" })))}
      </div>
      <Field invalid={capInvalid}>
        <FieldLabel>{t("projectDefaults.dailyCap")}</FieldLabel>
        <Input value={cap} onValueChange={setCap} inputMode="decimal" placeholder={t("projectDefaults.noCap")} className="w-40" />
        <FieldDescription>{t("projectDefaults.dailyCapHint")}</FieldDescription>
      </Field>
      <div className="flex items-center gap-3">
        <Button {...saveAction.button(() => void save(), { disabled: !dirty || capInvalid || update.isPending })} className="bg-primary text-primary-fg border-primary">
          {t("projectDefaults.save")}
        </Button>
        {status && <p role="status" className="text-muted-fg text-sm">{status}</p>}
      </div>
    </section>
  );
}

function normalize(d: ProjectDefaults): ProjectDefaults {
  return {
    ...(d.agent ? { agent: d.agent } : {}),
    ...(d.preset_id ? { preset_id: d.preset_id } : {}),
    ...(d.autonomy ? { autonomy: d.autonomy } : {}),
    ...(d.isolated != null ? { isolated: d.isolated } : {}),
    ...(d.max_daily_cost != null ? { max_daily_cost: d.max_daily_cost } : {}),
  };
}
