import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { cx } from "@/lib/cx";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, isAgentKind, type Project, type ProjectDefaults } from "@/api";
import { useAccounts } from "@/lib/run-choice";
import { useWorkspaces } from "@/lib/workspaces";
import { usePresets, useUpdateProject } from "@/lib/daemon";

const ANY = "any";

/** Escolhas locais têm prioridade sobre os padrões herdados. */
export function ProjectDefaultsForm({ project, onDraft }: {
  project: Pick<Project, "id" | "defaults">;
  onDraft?: (defaults: ProjectDefaults) => void;
}) {
  const { t } = useTranslation();
  const presets = usePresets().data ?? [];
  const update = useUpdateProject();
  const source = useWorkspaces().data?.find(w => w.primary_for.includes(project.id));
  const inherited = source?.defaults;
  const fallback = (value?: string, key = "projectDefaults.app") =>
    value ? t("ws.inherit", { value }) : t(key);
  const inheritedPreset = presets.find(p => p.id === inherited?.preset_id);
  const accounts = useAccounts("claude_code");
  const accountName = (name: string) => accounts.find((a) => a.name === name)?.label || name;
  const saved = project.defaults ?? {};
  const [draft, setDraft] = useState<ProjectDefaults>(saved);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => {
    setDraft(project.defaults ?? {});
  }, [project.defaults]);
  useEffect(() => {
    onDraft?.(normalize(draft));
  }, [draft, onDraft]);
  // O "salvo" de antes não vale para o que acabou de mudar.
  const change = (next: (current: ProjectDefaults) => ProjectDefaults) => {
    setDraft(next);
    setStatus(null);
  };
  const dirty = JSON.stringify(normalize(draft)) !== JSON.stringify(normalize(saved));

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
      await update.mutateAsync({ id: project.id, defaults: normalize(draft) });
      setStatus({ ok: true, text: t("projectDefaults.saved") });
    } catch (e) {
      setStatus({ ok: false, text: e instanceof Error ? e.message : t("projectDefaults.error") });
    }
  };

  return (
    <section aria-label={t("projectDefaults.title")} className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">{t("projectDefaults.title")}</h2>
      <p className="text-muted-fg text-xs">{t(onDraft ? "ws.defaults" : source ? "ws.restore" : "projectDefaults.hint")}</p>
      <div className="grid gap-3 sm:grid-cols-2">
        {choose(t("projectDefaults.preset"), draft.preset_id ?? ANY,
          [[ANY, fallback(inheritedPreset?.name, "projectDefaults.none")], ...presets.map((p) => [p.id, p.name] as [string, string])],
          (v) => change((d) => ({ ...d, preset_id: v === ANY ? null : v })))}
        {choose(t("projectDefaults.agent"), draft.agent ?? ANY,
          [[ANY, fallback(inherited?.agent ? AGENT_LABEL[inherited.agent] : undefined)], ...Object.entries(AGENT_LABEL)],
          (v) => change((d) => ({ ...d, agent: isAgentKind(v) ? v : null })))}
        {choose(t("projectDefaults.autonomy"), draft.autonomy ?? ANY,
          [[ANY, fallback(inherited?.autonomy ? t(`delegate.autonomy.${inherited.autonomy}`) : undefined)], ["read_only", t("delegate.autonomy.read_only")], ["full", t("delegate.autonomy.full")]],
          (v) => change((d) => ({ ...d, autonomy: v === "read_only" || v === "full" ? v : null })))}
        {choose(t("projectDefaults.worktree"), draft.isolated == null ? ANY : draft.isolated ? "yes" : "no",
          [[ANY, fallback(inherited?.isolated == null ? undefined : t(inherited.isolated ? "projectDefaults.yes" : "projectDefaults.no"))], ["yes", t("projectDefaults.yes")], ["no", t("projectDefaults.no")]],
          (v) => change((d) => ({ ...d, isolated: v === ANY ? null : v === "yes" })))}
        {(accounts.length > 0 || draft.account) && choose(t("delegate.account"), draft.account ?? ANY,
          [
            [ANY, fallback(inherited?.account ? accountName(inherited.account) : undefined)],
            ...accounts.map((a): [string, string] => [a.name, accountName(a.name)]),
            // A que saiu da lista continua à vista: é ela que faz o envio ser recusado.
            ...(draft.account && !accounts.some((a) => a.name === draft.account)
              ? [[draft.account, t("settings.claudeAccountMissing", { name: draft.account })] as [string, string]] : []),
          ],
          (v) => change((d) => ({ ...d, account: v === ANY ? undefined : v })))}
      </div>
      {!onDraft && <div className="flex items-center gap-3">
        <Button onClick={() => void save()} disabled={!dirty || update.isPending} className="bg-primary text-primary-fg border-primary">
          {t("projectDefaults.save")}
        </Button>
        {status && (
          <p role={status.ok ? "status" : "alert"} className={cx("text-sm", status.ok ? "text-muted-fg" : "text-failed")}>{status.text}</p>
        )}
      </div>}
    </section>
  );
}

function normalize(d: ProjectDefaults): ProjectDefaults {
  return {
    ...(d.agent ? { agent: d.agent } : {}),
    ...(d.preset_id ? { preset_id: d.preset_id } : {}),
    ...(d.autonomy ? { autonomy: d.autonomy } : {}),
    ...(d.isolated != null ? { isolated: d.isolated } : {}),
    ...(d.account ? { account: d.account } : {}),
  };
}
