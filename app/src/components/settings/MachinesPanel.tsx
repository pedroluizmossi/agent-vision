import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { BookOpenIcon, CheckIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { DialogClose } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import type { CentralInfo, MachineInfo, MachinesOverview, ProjectGrant, SharedProject } from "@/api";
import { useNow } from "@/hooks/use-now";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useInviteMachine, useMachineCatalog, useMachineGrants, useMachines, useProjects, useRemoveMachine, useSetMachineGrant } from "@/lib/daemon";
import { dateTimeShort, timeOfDay } from "@/lib/format";
import { REMOTE_PERMISSIONS } from "@/lib/remote-tasks";
import { useContact } from "@/components/delegate/RemoteSection";
import { Confirm } from "@/components/ReviewDialog";
import { CopyButton } from "@/components/CopyButton";
import { SettingLine, SettingsGroup } from "./SettingsGroup";

/** As máquinas ligadas a este computador e, se ele próprio é a máquina de outro, o que libera para lá. */
export function MachinesPanel() {
  const { t } = useTranslation();
  const query = useMachines();
  if (query.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("machines.loading")}</p>;
  if (query.isError) return <p role="alert" className="text-failed text-sm">{query.error.message}</p>;
  if (!query.data) return <p className="text-muted-fg text-sm">{t("machines.oldDaemon")}</p>;
  return (
    <div className="flex flex-col gap-5">
      <Machines overview={query.data} />
      {query.data.central && <Central central={query.data.central} />}
    </div>
  );
}

function GuideButton() {
  const { t } = useTranslation();
  // Um diálogo por vez: o guia abre no lugar das Configurações.
  return <DialogClose onClick={() => setTimeout(() => runAction("help.docs", "outras-maquinas", "button"), 0)}><BookOpenIcon aria-hidden /> <span>{t("machines.guide")}</span></DialogClose>;
}

function Machines({ overview: { listener, machines } }: { overview: MachinesOverview }) {
  const { t } = useTranslation();
  return (
    <SettingsGroup title={t("machines.title")} description={t("machines.description")}>
      {!listener.configured
        ? <SettingLine label={t("machines.off.title")} hint={t("machines.off.text")}><GuideButton /></SettingLine>
        : <Invite listener={listener} />}
      {machines.map((machine) => <MachineLine key={machine.id} machine={machine} />)}
      {!machines.length && <p className="text-muted-fg px-3 py-3 text-sm">{t("machines.none")}</p>}
    </SettingsGroup>
  );
}

function Invite({ listener }: { listener: MachinesOverview["listener"] }) {
  const { t } = useTranslation();
  const create = useInviteMachine();
  const [addr, setAddr] = useState("");
  const now = useNow(5_000);
  const invite = create.data;
  const command = invite && `av machine join ${invite.invite}`;
  const expired = !!invite && Date.parse(invite.expires_at) <= now;
  return (
    <SettingLine label={t("machines.invite.title")} hint={t("machines.invite.hint", { addr: listener.addr ?? listener.configured })} detail={<>
      {listener.error && <p role="alert" className="text-failed text-sm">{listener.error}</p>}
      {listener.warning && <p className="text-cancelled text-xs">{listener.warning}</p>}
      {command ? (
        <div className="flex flex-col gap-2">
          <p role="status" className={cx("text-sm", expired && "text-failed")}>
            {t(expired ? "machines.invite.expired" : "machines.invite.ready", { time: timeOfDay(invite.expires_at) })}
          </p>
          {!expired && (
            <div className="flex items-start gap-1">
              <Textarea readOnly rows={3} aria-label={t("machines.invite.command")} value={command} className="min-w-0 flex-1 font-mono text-xs break-all" />
              <CopyButton text={command} label={t("machines.invite.copy")} />
            </div>
          )}
          <Button className="self-start" onClick={() => create.reset()}>{t("machines.invite.done")}</Button>
        </div>
      ) : (
        <form onSubmit={(e) => { e.preventDefault(); create.mutate(addr.trim() || undefined); }}>
          <Field>
            <FieldLabel>{t("machines.invite.addr")}</FieldLabel>
            <div className="flex flex-wrap gap-2">
              <Input value={addr} onChange={(e) => setAddr(e.currentTarget.value)} placeholder="192.168.0.10:7318" className="min-w-48 flex-1" />
              <Button type="submit" disabled={create.isPending}>{t("machines.invite.create")}</Button>
            </div>
            <FieldDescription>{t("machines.invite.addrHint")}</FieldDescription>
          </Field>
        </form>
      )}
      {create.isError && <p role="alert" className="text-failed text-sm break-words">{create.error.message}</p>}
    </>}><GuideButton /></SettingLine>
  );
}

function MachineLine({ machine }: { machine: MachineInfo }) {
  const { t } = useTranslation();
  const contact = useContact();
  const remove = useRemoveMachine();
  const catalog = useMachineCatalog(machine.id);
  const projects = catalog.data?.catalog.projects ?? [];
  return (
    <SettingLine
      label={machine.name}
      hint={<span className="flex flex-wrap gap-x-2"><span className={machine.connected ? "text-completed" : undefined}>{contact(machine)}</span><span>{machine.os}</span><span>av {machine.version}</span></span>}
      detail={catalog.isSuccess && (
        projects.length ? (
          <ul aria-label={t("machines.shares", { machine: machine.name })} className="flex flex-col gap-0.5 text-xs">
            {projects.map((project) => <li key={project.id}><span className="font-medium">{project.name}</span> <span className="text-muted-fg">{sharedText(project, t)}</span></li>)}
          </ul>
        ) : <p className="text-muted-fg text-xs">{t(catalog.data ? "machines.sharesNothing" : "machines.sharesUnknown")}</p>
      )}
    >
      <Confirm
        trigger={<><Trash2Icon aria-hidden /> <span className="sr-only">{t("machines.removeName", { machine: machine.name })}</span><span aria-hidden>{t("machines.remove")}</span></>}
        triggerClassName="text-failed" disabled={remove.isPending} title={t("machines.removeTitle", { machine: machine.name })} description={t("machines.removeText")}
        confirm={t("machines.remove")} destructive
        onConfirm={() => remove.mutate(machine.id, { onError: (e) => toast.error(t("machines.removeError"), { description: e.message }) })}
      />
    </SettingLine>
  );
}

const sharedText = (project: SharedProject, t: (key: string) => string) =>
  [t("machines.permission.base"), ...REMOTE_PERMISSIONS.filter((p) => project.permissions.includes(p)).map((p) => t(`machines.permission.${p}`)), t(project.full ? "machines.full.on" : "machines.full.off")].join(" · ");

function Central({ central }: { central: CentralInfo }) {
  const { t } = useTranslation();
  const grants = useMachineGrants(true);
  const projects = useProjects().data ?? [];
  // Uma liberação cujo projeto saiu da lista daqui continua valendo: precisa aparecer para poder ser retirada.
  const gone = (grants.data?.grants ?? []).filter((grant) => !projects.some((p) => p.id === grant.project_id)).map((grant) => ({ id: grant.project_id, name: grant.name }));
  return (
    <SettingsGroup title={t("machines.central.title", { central: central.name })} description={t("machines.central.description", { central: central.name })}>
      <SettingLine label={t("machines.central.link")} hint={<>
        {t(`machines.central.state.${central.state}`, { since: dateTimeShort(central.since) })}{central.reason && <>: {central.reason}</>}
        {central.warning && <span className="text-cancelled block">{central.warning}</span>}
      </>} />
      {grants.isPending && <p role="status" className="av-shimmer text-muted-fg px-3 py-3 text-sm">{t("machines.loading")}</p>}
      {grants.isError && <p role="alert" className="text-failed px-3 py-3 text-sm">{grants.error.message}</p>}
      {grants.data && [...projects, ...gone].map((project) => (
        <GrantLine key={project.id} project={project} central={central.name} grant={grants.data.grants.find((grant) => grant.project_id === project.id)} />
      ))}
      {grants.data && !projects.length && !gone.length && <p className="text-muted-fg px-3 py-3 text-sm">{t("machines.central.noProjects")}</p>}
    </SettingsGroup>
  );
}

function GrantLine({ project, central, grant }: { project: { id: string; name: string }; central: string; grant?: ProjectGrant }) {
  const { t } = useTranslation();
  const save = useSetMachineGrant();
  /** O que pede confirmação antes: a conversa passa a sair daqui, ou o agent passa a ter o acesso da conta. */
  const [asking, setAsking] = useState<"share" | "full" | null>(null);
  const label = useId();
  const codeHint = useId();
  const put = (next: Omit<ProjectGrant, "project_id"> | null) =>
    save.mutate({ project: project.id, grant: next }, { onError: (e) => toast.error(t("machines.grantError"), { description: e.message }) });
  const held = { permissions: grant?.permissions ?? [], full: grant?.full ?? false };
  return (
    <SettingLine inline label={<span id={label}>{project.name}</span>} hint={t(grant ? "machines.grant.on" : "machines.grant.off")} detail={<>
      {grant && (
        <div role="group" aria-labelledby={label} className="flex flex-wrap gap-x-4 gap-y-1.5 text-sm">
          {REMOTE_PERMISSIONS.map((permission) => (
            <label key={permission} className="inline-flex items-center gap-1.5">
              <Checkbox checked={held.permissions.includes(permission)} disabled={save.isPending} aria-describedby={permission === "code" ? codeHint : undefined}
                onCheckedChange={(on) => put({ ...held, permissions: REMOTE_PERMISSIONS.filter((p) => (p === permission ? on === true : held.permissions.includes(p))) })}>
                <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
              </Checkbox>
              {t(`machines.permission.${permission}`)}
            </label>
          ))}
          <label className="inline-flex items-center gap-1.5">
            <Checkbox checked={held.full} disabled={save.isPending} onCheckedChange={(on) => (on === true ? setAsking("full") : put({ ...held, full: false }))}>
              <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
            </Checkbox>
            {t("machines.full.label")}
          </label>
        </div>
      )}
      {grant && <p id={codeHint} className="text-muted-fg text-xs">{t("machines.permission.codeHint", { central })}</p>}
      <AlertDialog open={asking !== null} onOpenChange={(open, details) => {
        if (open) return;
        if (details.returnValue === "confirm") put(asking === "full" ? { ...held, full: true } : held);
        setAsking(null);
      }}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{t(asking === "full" ? "machines.full.title" : "machines.grant.title", { project: project.name, central })}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t(asking === "full" ? "machines.full.text" : "machines.grant.text", { project: project.name, central })}</AlertDialogDescription>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" data-variant="solid">{t(asking === "full" ? "machines.full.confirm" : "machines.grant.confirm")}</AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </>}>
      <Switch aria-label={t("machines.grant.switch", { project: project.name })} checked={!!grant} disabled={save.isPending}
        onCheckedChange={(on) => (on ? setAsking("share") : put(null))}>
        <SwitchThumb />
      </Switch>
    </SettingLine>
  );
}
