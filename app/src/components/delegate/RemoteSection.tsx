import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { AgentKind, Autonomy, MachineInfo } from "@/api";
import { AUTONOMIES } from "@/lib/autonomy";
import { cx } from "@/lib/cx";
import { dateTimeShort } from "@/lib/format";
import { resolveRemoteFields } from "@/lib/remote-delegate";
import type { RemoteDelegate } from "./use-remote-delegate";

const HERE = "here";

/** O estado do contato com uma máquina, em texto. */
export function useContact() {
  const { t } = useTranslation();
  return (machine: MachineInfo) => machine.connected ? t("machines.connected")
    : machine.last_seen_at ? t("machines.lostSince", { since: dateTimeShort(machine.last_seen_at) }) : t("machines.neverSeen");
}

/** Onde a tarefa roda. Vem primeiro porque é a máquina que define as outras listas; sem nenhuma ligada, não aparece. */
export function MachineField({ remote }: { remote: RemoteDelegate }) {
  const { t } = useTranslation();
  const contact = useContact();
  if (!remote.machines.length) return null;
  const { machine } = remote;
  return (
    <Field>
      <FieldLabel>{t("machines.machine")}</FieldLabel>
      <Select value={machine?.id ?? HERE} onValueChange={(value) => remote.choose(typeof value === "string" && value !== HERE ? value : null)}
        items={[{ value: HERE, label: t("machines.here") }, ...remote.machines.map((m) => ({ value: m.id, label: m.name }))]}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value={HERE}>{t("machines.here")}</SelectItem>
          {remote.machines.map((m) => (
            <SelectItem key={m.id} value={m.id} className="flex flex-col items-start gap-0">
              <span>{m.name}</span>
              <span className={cx("text-xs", m.connected ? "text-completed" : "text-muted-fg")}>{contact(m)}</span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <FieldDescription>
        {machine ? <>{contact(machine)}{!machine.connected && <>. {t("remote.willWait")}</>}</> : t("machines.hereHint")}
      </FieldDescription>
    </Field>
  );
}

function Choice({ label, value, options, blank, hint, disabled, onChange }: {
  label: string;
  value: string | undefined;
  options: readonly { id: string; label: string }[];
  /** A opção que deixa a escolha com a máquina. */
  blank?: string;
  hint?: string;
  disabled?: boolean;
  onChange: (value: string | null) => void;
}) {
  const items = [...(blank ? [{ value: "", label: blank }] : []), ...options.map((o) => ({ value: o.id, label: o.label }))];
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value ?? ""} onValueChange={(next) => onChange(typeof next === "string" && next ? next : null)} items={items} disabled={disabled}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
      </Select>
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}

/** As escolhas da tarefa pelo catálogo da máquina: só o que ela tem e liberou. */
export function RemoteSection({ remote }: { remote: RemoteDelegate }) {
  const { t } = useTranslation();
  const { machine, catalog, fields, change } = remote;
  if (!machine) return null;
  if (catalog.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("remote.catalog.loading", { machine: machine.name })}</p>;
  if (catalog.isError) return <p role="alert" className="text-failed text-sm">{catalog.error.message}</p>;
  const offer = catalog.data?.catalog;
  if (!offer) return <p role="status" className="text-muted-fg text-sm">{t("remote.catalog.never", { machine: machine.name })}</p>;
  if (!offer.projects.length) return <p role="status" className="text-muted-fg text-sm">{t("remote.catalog.empty", { machine: machine.name })}</p>;
  const { project, preset, agent, account, model, effort, autonomy, isolated } = resolveRemoteFields(fields, offer);
  const standard = t("remote.machineDefault");
  return (
    <div className="flex shrink-0 flex-col gap-4">
      {!catalog.data!.online && (
        <p role="status" className="border-line text-muted-fg rounded-lg border p-3 text-sm">{t("remote.catalog.old", { machine: machine.name, since: dateTimeShort(catalog.data!.fetched_at) })}</p>
      )}
      <div className="grid items-start gap-4 md:grid-cols-2">
        <Choice label={t("delegate.project")} value={project?.id} options={offer.projects.map((p) => ({ id: p.id, label: p.name }))} onChange={(projectId) => change({ projectId })}
          hint={project ? undefined : t("remote.pickProject", { machine: machine.name })} />
        {offer.presets.length > 0 && (
          <Choice label={t("remote.preset")} value={preset?.id} options={offer.presets.map((p) => ({ id: p.id, label: p.name }))} blank={t("remote.noPreset")}
            onChange={(presetId) => change({ presetId, account: null, model: null, effort: null })} />
        )}
        <Choice label={t("delegate.agent")} value={preset ? preset.agent : agent?.kind} options={offer.agents.map((a) => ({ id: a.kind, label: a.label }))} blank={standard}
          disabled={!!preset} hint={preset ? t("remote.agentOfPreset") : undefined}
          onChange={(kind) => change({ agent: kind as AgentKind | null, account: null, model: null, effort: null })} />
        {agent && agent.accounts.length > 0 && (
          <Choice label={t("remote.account")} value={account?.id} options={agent.accounts} blank={standard} onChange={(id) => change({ account: id })} />
        )}
        {agent && (
          <Choice label={t("delegate.model")} value={model?.id} options={agent.models} blank={preset ? t("remote.presetDefault") : standard}
            onChange={(id) => change({ model: id, effort: null })} />
        )}
        {model && model.efforts.length > 0 && (
          <Choice label={t("delegate.effort")} value={effort} blank={standard}
            options={model.efforts.map((id) => ({ id, label: t(`delegate.effort.${id}`, { defaultValue: id }) }))} onChange={(id) => change({ effort: id })} />
        )}
        <div className="flex flex-col gap-[calc(var(--ui-spacing)*1.5)]">
          <span aria-hidden className="text-sm font-medium">{t("delegate.autonomy")}</span>
          <SegmentedControl aria-label={t("delegate.autonomy")} value={autonomy} disabled={!project?.full}
            onValueChange={(value) => value && change({ autonomy: value as Autonomy })} className="w-full">
            <SegmentedControlIndicator />
            {AUTONOMIES.map((id) => <SegmentedControlItem key={id} value={id} className="flex-1">{t(`delegate.autonomy.${id}`)}</SegmentedControlItem>)}
          </SegmentedControl>
          <p className="text-muted-fg text-sm">{project && t(project.full ? `remote.autonomyHint.${autonomy}` : "remote.readOnlyOnly", { machine: machine.name })}</p>
        </div>
        <Field>
          <div className="flex items-start justify-between gap-4">
            <div className="flex min-w-0 flex-col gap-1">
              <FieldLabel>{t("delegate.isolate")}</FieldLabel>
              <FieldDescription>{t(!project || project.git ? "remote.isolateHint" : "delegate.isolateUnavailable")}</FieldDescription>
            </div>
            <Switch checked={isolated} onCheckedChange={(on) => change({ isolated: on })} disabled={!project?.git}><SwitchThumb /></Switch>
          </div>
        </Field>
      </div>
    </div>
  );
}
