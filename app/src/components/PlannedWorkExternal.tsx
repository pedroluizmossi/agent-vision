import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { ExternalLinkIcon, PlusIcon, Settings2Icon, XIcon } from "lucide-react";
import { api, type PlannedWorkItem, type PlannedWorkKind, type PlannedWorkPolicy, type PlannedWorkStatus, type PlannedWorkSyncDirection } from "@/api";
import { useProjectIntegrations, useProjects } from "@/lib/daemon";
import { dateTime } from "@/lib/format";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { invalidatePlannedWork, WORK_KINDS } from "@/lib/planned-work";
import { itemNumber, sourceName } from "@/lib/work-item-sources";
import { defineControl } from "@/lib/control-actions";

const importRemoveAction = defineControl("plannedWorkExternal.importRemove", "plannedWork.external.importRemove");
const importAddAction = defineControl("plannedWorkExternal.importAdd", "plannedWork.external.importAdd");
const openAction = defineControl("plannedWorkExternal.open", "contextMenu.actions");
const readRemoteAction = defineControl("plannedWorkExternal.readRemote", "plannedWork.external.readRemote");
const publishConfirmAction = defineControl("plannedWorkExternal.publishConfirm", "plannedWork.external.publishConfirm");
const unlinkAction = defineControl("plannedWorkExternal.unlink", "plannedWork.external.unlink");


const STATUSES: PlannedWorkStatus[] = ["open", "in_progress", "waiting", "in_review", "accepted"];
const MODES = ["manual", "automatic"] as const;
const DIRECTIONS = ["inbound", "outbound", "both"] as const;
const AUTHORITIES = ["local", "remote"] as const;
const policiesKey = (projectId: string) => ["planned-work-policies", projectId] as const;

function usePolicies(projectId: string, enabled = true) {
  return useQuery({ queryKey: policiesKey(projectId), queryFn: () => api.plannedWorkPolicies(projectId), enabled });
}

/** Políticas de sincronização do projeto; sem `projectId` (todos os projetos), o diálogo deixa escolher. */
export function PlannedWorkPolicies({ projectId }: { projectId?: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const projects = useProjects().data ?? [];
  const [chosen, setChosen] = useState<string | null>(null);
  const project = projectId ?? chosen ?? (projects.length === 1 ? projects[0].id : null);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger><Settings2Icon aria-hidden /> {t("plannedWork.external.policies")}</DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <DialogTitle>{t("plannedWork.external.policies")}</DialogTitle>
        {open && (
          <>
            <p className="text-muted-fg text-sm">{t("plannedWork.external.policyHint")}</p>
            {!projectId && (
              <ChoiceField label={t("plannedWork.external.project")} value={project} onChange={setChosen}
                placeholder={t("work.new.chooseProject")} options={projects.map(({ id, name }) => ({ value: id, label: name }))} />
            )}
            {project && <ProjectPolicies key={project} projectId={project} />}
          </>
        )}
        <DialogClose className="self-end">{t("plannedWork.external.close")}</DialogClose>
      </DialogContent>
    </Dialog>
  );
}

function ProjectPolicies({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const policies = usePolicies(projectId);
  const integrations = useProjectIntegrations(projectId);
  return (
    <>
      {(policies.isPending || integrations.isPending) && <p role="status" className="text-muted-fg text-sm">{t("plannedWork.external.loading")}</p>}
      {policies.isError && <p role="alert" className="text-failed text-sm">{policies.error.message}</p>}
      {integrations.isError && <p role="alert" className="text-failed text-sm">{integrations.error.message}</p>}
      {policies.data && integrations.data && (
        <PolicySettings projectId={projectId} policies={policies.data} providers={
          [...new Set([...integrations.data.map((source) => source.provider), ...policies.data.map((policy) => policy.provider)])]
            .map((provider) => ({ value: provider, label: sourceName(t, provider, integrations.data.find((source) => source.provider === provider)) }))
        } />
      )}
    </>
  );
}

interface ImportRow {
  key: number;
  type: string;
  kind: PlannedWorkKind;
}

const importRows = (policy: PlannedWorkPolicy): ImportRow[] =>
  Object.entries(policy.import ?? {}).map(([type, kind], key) => ({ key, type, kind }));

/** Tipo da fonte → nível em que ele é trazido da Entrada. Lista vazia: vale o padrão do app. */
function ImportMapping({ rows, onChange }: { rows: ImportRow[]; onChange: (rows: ImportRow[]) => void }) {
  const { t } = useTranslation();
  const set = (key: number, patch: Partial<ImportRow>) => onChange(rows.map((row) => (row.key === key ? { ...row, ...patch } : row)));
  return (
    <fieldset className="flex min-w-0 flex-col gap-2">
      <legend className="text-sm font-semibold">{t("plannedWork.external.import")}</legend>
      <p className="text-muted-fg text-xs">{t("plannedWork.external.importHint")}</p>
      {rows.map((row, i) => (
        <div key={row.key} className="flex min-w-0 items-end gap-2">
          <Field className="min-w-0 flex-1">
            <FieldLabel>{t("plannedWork.external.importType", { number: i + 1 })}</FieldLabel>
            <Input value={row.type} onValueChange={(type) => set(row.key, { type })} placeholder="User Story" />
          </Field>
          <div className="min-w-0 flex-1">
            <ChoiceField label={t("plannedWork.external.importKind", { number: i + 1 })} value={row.kind}
              options={WORK_KINDS.map((value) => ({ value, label: t(`plannedWork.kind.${value}`) }))}
              onChange={(kind) => set(row.key, { kind })} />
          </div>
          <Button data-variant="ghost" aria-label={t("plannedWork.external.importRemove", { type: row.type || i + 1 })}
            {...importRemoveAction.button(() => onChange(rows.filter(({ key }) => key !== row.key)))}>
            <XIcon aria-hidden className="size-4" />
          </Button>
        </div>
      ))}
      <Button className="self-start" {...importAddAction.button(() => onChange([
        ...rows, { key: Math.max(-1, ...rows.map(({ key }) => key)) + 1, type: "", kind: "task" },
      ]))}>
        <PlusIcon aria-hidden /> {t("plannedWork.external.importAdd")}
      </Button>
    </fieldset>
  );
}

function PolicySettings({ projectId, policies, providers }: {
  projectId: string;
  policies: PlannedWorkPolicy[];
  providers: { value: string; label: string }[];
}) {
  const { t } = useTranslation();
  const [chosen, setChosen] = useState<string | null>(null);
  const provider = chosen ?? providers[0]?.value;
  return provider ? (
    <>
      <ChoiceField label={t("plannedWork.external.provider")} value={provider} options={providers} onChange={setChosen} />
      <PolicyForm key={provider} projectId={projectId} policy={policies.find((policy) => policy.provider === provider) ?? {
        provider, mode: "manual", direction: "both", authority: "local", states: {},
      }} />
    </>
  ) : <p className="text-muted-fg text-sm">{t("plannedWork.external.noProviders")}</p>;
}

function PolicyForm({ projectId, policy }: { projectId: string; policy: PlannedWorkPolicy }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [draft, setDraft] = useState(policy);
  const [imports, setImports] = useState(() => importRows(policy));
  const key = policiesKey(projectId);
  const save = useMutation({
    mutationFn: (next: PlannedWorkPolicy) => api.savePlannedWorkPolicies(projectId, [
      ...(client.getQueryData<PlannedWorkPolicy[]>(key) ?? []).filter(({ provider }) => provider !== next.provider), next,
    ]),
    onSuccess: (policies) => {
      client.setQueryData(key, policies);
      // O nível em que cada item entra vem na lista.
      void client.invalidateQueries({ queryKey: ["work-items", projectId] });
      const saved = policies.find(({ provider }) => provider === policy.provider);
      if (saved) {
        setDraft(saved);
        setImports(importRows(saved));
      }
      toast.success(t("plannedWork.external.policySaved"));
    },
  });
  return (
    <form className="flex flex-col gap-3" onSubmit={(event) => {
      event.preventDefault();
      if (save.isPending) return;
      const states: PlannedWorkPolicy["states"] = {};
      for (const status of STATUSES) {
        const remote = draft.states[status]?.trim();
        if (remote) states[status] = remote;
      }
      const types = imports.flatMap(({ type, kind }) => (type.trim() ? [[type.trim(), kind] as const] : []));
      save.mutate({ ...draft, states, import: types.length ? Object.fromEntries(types) : undefined });
    }}>
      <ChoiceField label={t("plannedWork.external.mode")} value={draft.mode}
        options={MODES.map((value) => ({ value, label: t(`plannedWork.external.mode.${value}`) }))}
        onChange={(mode) => setDraft((current) => ({ ...current, mode }))} />
      <ChoiceField label={t("plannedWork.external.direction")} value={draft.direction} disabled={draft.mode === "manual"}
        options={DIRECTIONS.map((value) => ({ value, label: t(`plannedWork.external.direction.${value}`) }))}
        onChange={(direction) => setDraft((current) => ({ ...current, direction }))} />
      <ChoiceField label={t("plannedWork.external.authority")} value={draft.authority} disabled={draft.mode === "manual"}
        options={AUTHORITIES.map((value) => ({ value, label: t(`plannedWork.external.authority.${value}`) }))}
        onChange={(authority) => setDraft((current) => ({ ...current, authority }))} />
      <fieldset className="flex min-w-0 flex-col gap-2">
        <legend className="text-sm font-semibold">{t("plannedWork.external.mapping")}</legend>
        <p className="text-muted-fg text-xs">{t("plannedWork.external.mappingHint")}</p>
        {STATUSES.map((status) => (
          <Field key={status}>
            <FieldLabel>{t("plannedWork.external.remoteFor", { status: t(`plannedWork.status.${status}`) })}</FieldLabel>
            <Input value={draft.states[status] ?? ""} onValueChange={(value) => setDraft((current) => ({
              ...current, states: { ...current.states, [status]: value },
            }))} />
          </Field>
        ))}
      </fieldset>
      <ImportMapping rows={imports} onChange={setImports} />
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
      <Button type="submit" data-variant="solid" className="self-end" disabled={save.isPending}
        data-agent-confirm={draft.mode === "automatic" ? t("plannedWork.external.enableConfirm") : undefined}>
        {t("plannedWork.external.savePolicy")}
      </Button>
    </form>
  );
}

function ChoiceField<T extends string>({ label, value, options, onChange, disabled, placeholder }: {
  label: string;
  value: T | null;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
  disabled?: boolean;
  placeholder?: string;
}) {
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value} items={options} disabled={disabled} onValueChange={(next) => {
        if (next !== null) onChange(next);
      }}>
        <SelectTrigger className="w-full"><SelectValue placeholder={placeholder} /></SelectTrigger>
        <SelectContent>
          {options.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}
        </SelectContent>
      </Select>
    </Field>
  );
}

export function PlannedWorkExternal({ item }: { item: PlannedWorkItem }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const projectId = item.project_id;
  const key = ["planned-work-external", projectId, item.id];
  const integrations = useProjectIntegrations(projectId);
  const link = useQuery({
    queryKey: key,
    queryFn: () => api.plannedWorkExternalLink(projectId, item.id),
    refetchOnMount: "always",
    refetchInterval: (query) => query.state.data ? 5_000 : false,
  });
  const policies = usePolicies(projectId, !!link.data);
  const [source, setSource] = useState<string | null>(null);
  const [remoteId, setRemoteId] = useState("");
  const action = useMutation({
    mutationFn: (operation: "link" | "unlink" | PlannedWorkSyncDirection) => {
      if (operation === "link" && provider) {
        return api.linkPlannedWorkExternal(projectId, item.id, { provider, item: remoteId.trim() });
      }
      if (operation === "unlink") return api.unlinkPlannedWorkExternal(projectId, item.id).then(() => null);
      if (operation !== "link") return api.syncPlannedWorkExternal(projectId, item.id, operation);
      return Promise.reject(new Error(t("plannedWork.external.noProviders")));
    },
    onSuccess: (value, operation) => {
      client.setQueryData(key, value);
      if (operation === "link") setRemoteId("");
      if (operation === "inbound") void invalidatePlannedWork(client);
      if (!value?.error) toast.success(t(`plannedWork.external.done.${operation}`));
    },
    onSettled: () => void client.invalidateQueries({ queryKey: key }),
  });
  const provider = source ?? integrations.data?.[0]?.provider;
  const linked = link.data;
  const policy = policies.data?.find((entry) => entry.provider === linked?.provider);
  const sourceInfo = integrations.data?.find((entry) => entry.provider === linked?.provider);
  const target = linked ? `${sourceName(t, linked.provider, sourceInfo)} · ${itemNumber(linked.provider, linked.item)}` : "";
  const url = externalHttpsUrl(linked?.url ?? null);
  const outboundState = policy?.states[item.status];
  const outboundDescription = t("plannedWork.external.outboundConfirm", { target, state: outboundState });
  return (
    <div className="border-line flex flex-col gap-2 border-t pt-3">
      <h3 className="text-sm font-medium">{t("plannedWork.external.title")}</h3>
      {link.isPending && <p role="status" className="text-muted-fg text-sm">{t("plannedWork.external.loading")}</p>}
      {link.isError && <p role="alert" className="text-failed text-sm">{link.error.message}</p>}
      {linked ? (
        <>
          {url ? (
            <Button className="self-start" {...openAction.button(() => {
              void openExternal(url.href).catch((error: Error) => toast.error(t("workItems.openError"), { description: error.message }));
            })}><ExternalLinkIcon aria-hidden /> {target}</Button>
          ) : <p className="text-sm">{target}</p>}
          <div className="text-muted-fg flex flex-col gap-1 text-xs">
            <p>{t("plannedWork.external.modeSummary", { mode: t(`plannedWork.external.mode.${policy?.mode ?? "manual"}`) })}</p>
            {linked.remote_state && <p>{t("plannedWork.external.remoteState", { state: linked.remote_state })}</p>}
            <p>{linked.synced_at ? t("plannedWork.external.synced", { time: dateTime(linked.synced_at) }) : t("plannedWork.external.notSynced")}</p>
          </div>
          {linked.error && <p role="status" className="text-failed text-sm">{t("plannedWork.external.syncError", { error: linked.error })}</p>}
          {policies.isError && <p role="alert" className="text-failed text-sm">{policies.error.message}</p>}
          <div className="flex flex-wrap gap-2">
            <Button {...readRemoteAction.button(() => action.mutate("inbound"), { disabled: action.isPending })}>
              {t("plannedWork.external.readRemote")}
            </Button>
            <AlertDialog>
              <AlertDialogTrigger disabled={!outboundState || action.isPending}>{t("plannedWork.external.publish")}</AlertDialogTrigger>
              <AlertDialogBackdrop />
              <AlertDialogContent className="modal-confirm">
                <AlertDialogTitle>{t("plannedWork.external.publishQuestion")}</AlertDialogTitle>
                <AlertDialogDescription>{outboundDescription}</AlertDialogDescription>
                <div className="flex justify-end gap-2">
                  <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
                  <AlertDialogClose data-variant="solid" value="confirm"
                    {...publishConfirmAction.button(() => { if (outboundState) action.mutate("outbound"); }, { confirm: outboundDescription })}>
                    {t("plannedWork.external.publishConfirm")}
                  </AlertDialogClose>
                </div>
              </AlertDialogContent>
            </AlertDialog>
            <Button
              {...unlinkAction.button(() => action.mutate("unlink"), { disabled: action.isPending, confirm: t("plannedWork.external.unlinkConfirm", { target }) })}>
              {t("plannedWork.external.unlink")}
            </Button>
          </div>
          {policies.data && !outboundState && <p className="text-muted-fg text-xs">{t("plannedWork.external.noMapping")}</p>}
        </>
      ) : link.isSuccess && (
        integrations.data?.length ? (
          <form className="flex flex-col gap-2" onSubmit={(event) => {
            event.preventDefault();
            if (provider && remoteId.trim() && !action.isPending) action.mutate("link");
          }}>
            <ChoiceField label={t("plannedWork.external.provider")} value={provider ?? null} onChange={setSource}
              options={integrations.data.map((source) => ({ value: source.provider, label: sourceName(t, source.provider, source) }))} />
            <Field>
              <FieldLabel>{t("plannedWork.external.remoteId")}</FieldLabel>
              <Input required value={remoteId} onValueChange={setRemoteId} />
            </Field>
            <Button type="submit" data-agent-confirm={t("plannedWork.external.linkConfirm", { id: remoteId })}
              disabled={!remoteId.trim() || action.isPending}>{t("plannedWork.external.link")}</Button>
            <FieldDescription>{t("plannedWork.external.linkHint")}</FieldDescription>
          </form>
        ) : <p className="text-muted-fg text-sm">{t(integrations.isPending ? "plannedWork.external.loading" : "plannedWork.external.noProviders")}</p>
      )}
      {integrations.isError && <p role="alert" className="text-failed text-sm">{integrations.error.message}</p>}
      {action.isError && <p role="alert" className="text-failed text-sm">{action.error.message}</p>}
    </div>
  );
}
