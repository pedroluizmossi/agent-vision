import { RowMenu } from "@/components/menus/ActionMenu";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, CheckIcon, DownloadIcon, PencilIcon, PlusIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { api, type Connection, type ConnectionCandidate, type ConnectionToolUsage } from "@/api";
import { ActionButton, ActionMenuItem } from "@/components/ActionButton";
import { CliLinksBlock } from "@/components/settings/CliLinksBlock";
import { ConnectionDialog } from "@/components/settings/ConnectionDialog";
import { StoreLink } from "@/components/settings/custom";
import {
  joinCommand,
  useConnectionCandidates,
  useConnectionRefs,
  useConnectionUsage,
  useConnections,
} from "@/lib/connections";
import { useResolvedAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { bytes, count, dateTime, relative } from "@/lib/format";
import { useQueryClient } from "@tanstack/react-query";
import { Disclosure } from "@/components/Disclosure";

const USAGE_DAYS = 7;

/**
 * Conexões: os servidores MCP que o daemon entrega às tarefas e às sessões do terminal (decisão 0013),
 * com a ligação das CLIs ao `av mcp`, a importação das configurações delas e o uso de cada ferramenta.
 */
export function ConnectionsPanel() {
  const { t } = useTranslation();
  const connections = useConnections();
  const usage = useConnectionUsage(USAGE_DAYS);
  // Criar e importar são formulários daqui; ligar, editar e apagar são ações da conexão (`ConnectionActionHost`).
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const list = connections.data ?? [];

  return (
    <section aria-labelledby="connections-title" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id="connections-title" className="text-sm font-medium">{t("connections.title")}</h3>
          <p className="text-muted-fg text-sm">{t("connections.description")}</p>
          <StoreLink type="connection" label={t("store.moreServers")} />
        </div>
        <div className="flex shrink-0 gap-2">
          <Button onClick={() => setImporting(true)}>
            <DownloadIcon aria-hidden className="size-4" /> {t("connections.import")}
          </Button>
          <Button onClick={() => setCreating(true)} className="bg-primary text-primary-fg border-primary">
            <PlusIcon aria-hidden className="size-4" /> {t("connections.new")}
          </Button>
        </div>
      </div>

      <CliLinksBlock />

      {connections.isRefetchError && <p role="alert" className="text-failed text-sm">{connections.error.message}</p>}
      {connections.isLoadingError ? (
        <p role="alert" className="text-failed text-sm">{connections.error.message}</p>
      ) : connections.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("connections.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("connections.empty")}</p>
      ) : (
        <ul aria-label={t("connections.list")} className="flex flex-col gap-2">
          {list.map((c) => (
            <ConnectionCard
              key={c.name}
              connection={c}
              usage={(usage.data?.usage ?? []).filter((u) => u.source === `mcp:${c.name}`)}
              running={usage.data?.running.includes(c.name) ?? false}
            />
          ))}
        </ul>
      )}

      <UsageBlock usage={usage.data?.usage ?? []} />

      <ConnectionDialog open={creating} editing={null} onClose={() => setCreating(false)} />
      <ConnectionImportDialog open={importing} onClose={() => setImporting(false)} existing={list} />
    </section>
  );
}

function transportText(c: Connection): string {
  return c.transport.kind === "http" ? c.transport.url : joinCommand(c.transport.command);
}

function ConnectionCard({ connection: c, usage, running }: {
  connection: Connection;
  usage: ConnectionToolUsage[];
  running: boolean;
}) {
  const { t } = useTranslation();
  const target = { kind: "connection" as const, connection: c };
  // O interruptor é a mesma ação do item "Desativar"/"Ativar" do menu, desligado junto enquanto salva.
  const toggle = useResolvedAction("connection.toggle", target, "button");
  const calls = usage.reduce((n, u) => n + u.calls, 0);
  const errors = usage.reduce((n, u) => n + u.errors, 0);
  const pills = [
    c.everywhere && t("connections.pill.everywhere"),
    c.terminal && t("connections.pill.terminal"),
    c.transport.kind === "stdio" && running && t("connections.pill.running"),
  ].filter((p): p is string => !!p);

  const refs = useConnectionRefs(c.name);
  const usedBy = [
    refs.presets.length > 0 && t("skills.usedPresets", { names: refs.presets.join(", ") }),
    refs.projects.length > 0 && t("skills.usedProjects", { names: refs.projects.join(", ") }),
    refs.workspaces.length > 0 && t("skills.usedWorkspaces", { names: refs.workspaces.join(", ") }),
  ].filter(Boolean).join(" · ");

  const edit = t("connections.edit", { name: c.name });
  const remove = t("connections.delete", { name: c.name });
  return (
    <RowMenu items={<>
      <ActionMenuItem id="connection.toggle" target={target} />
      <ActionMenuItem id="connection.edit" target={target}>{edit}</ActionMenuItem>
      <ActionMenuItem id="connection.delete" target={target}>{remove}</ActionMenuItem>
    </>}><li aria-label={c.name} className={cx("border-line flex flex-col gap-1.5 rounded-lg border p-3", !c.enabled && "opacity-70")}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-sm font-medium">{c.name}</span>
        <span className="text-muted-fg text-xs">{c.transport.kind === "http" ? t("connections.http") : t("connections.stdio")}</span>
        {c.package && <span className="border-line text-muted-fg rounded-pill border px-2 text-xs">{t("store.fromStore")}</span>}
        {pills.map((p) => (
          <span key={p} className="bg-muted rounded-pill px-2 py-0.5 text-xs">{p}</span>
        ))}
        <span className="ml-auto flex items-center gap-1">
          <Switch
            aria-label={t("connections.enabledFor", { name: c.name })}
            data-action-id="connection.toggle"
            checked={c.enabled}
            disabled={!toggle || toggle.disabled}
            onCheckedChange={() => { toggle?.run(); }}
          >
            <SwitchThumb />
          </Switch>
          <ActionButton id="connection.edit" target={target} aria-label={edit} hint={edit}>
            <PencilIcon aria-hidden className="size-4" />
          </ActionButton>
          <ActionButton id="connection.delete" target={target} aria-label={remove} hint={remove}>
            <Trash2Icon aria-hidden className="size-4" />
          </ActionButton>
        </span>
      </div>
      {c.description && <p className="text-sm">{c.description}</p>}
      {c.blocked && <p className="text-failed text-sm">{t("store.blocked.connection", { reason: c.blocked })}</p>}
      <code className="text-muted-fg font-mono text-xs break-all">{transportText(c)}</code>
      {c.note && (
        <p className="text-failed flex items-start gap-1.5 text-xs">
          <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span>{c.note}</span>
        </p>
      )}
      {usedBy && <p className="text-muted-fg text-xs">{usedBy}</p>}
      {calls > 0 && (
        <p className="text-muted-fg text-xs tabular-nums">
          {t("connections.usageLine", { calls: count(calls), days: USAGE_DAYS })}
          {errors > 0 && <span className="text-failed"> · {t("connections.usageErrors", { count: errors })}</span>}
        </p>
      )}
    </li></RowMenu>
  );
}

type UsageGroup = "outside" | "own";
const USAGE_GROUPS: readonly UsageGroup[] = ["outside", "own"];

/** Conexões, plugins e skills são do usuário; o resto vem com o agent-vision (delegar, serviços, perguntas...). */
const usageGroup = (source: string): UsageGroup => /^(mcp|plugin):/.test(source) || source === "skills" ? "outside" : "own";

function UsageBlock({ usage }: { usage: ConnectionToolUsage[] }) {
  const { t } = useTranslation();
  const [group, setGroup] = useState<UsageGroup>("outside");
  const now = Date.now();
  if (usage.length === 0) return null;
  const rows = usage.filter((u) => usageGroup(u.source) === group);
  // `catalog` e `unknown` não têm ferramenta: são o que falhou antes de haver uma.
  const name = (u: ConnectionToolUsage) => u.tool ? `${u.source} · ${u.tool}` : t(`connections.usageSource.${u.source}`, { defaultValue: u.source });
  const failures = (u: ConnectionToolUsage) => u.failures.map((f) => `${t(`connections.outcome.${f.outcome}`)} (${count(f.calls)})`).join(", ");
  return (
    <Disclosure className="border-line rounded-lg border p-3" triggerClassName="p-0 text-sm" summary={t("connections.usageTitle", { days: USAGE_DAYS })}>
      <SegmentedControl aria-label={t("connections.usageGroup")} value={group} className="mt-3"
        onValueChange={(value) => setGroup(USAGE_GROUPS.find((g) => g === value) ?? group)}>
        <SegmentedControlIndicator />
        {USAGE_GROUPS.map((g) => <SegmentedControlItem key={g} value={g}>{t(`connections.usageGroup.${g}`)}</SegmentedControlItem>)}
      </SegmentedControl>
      {rows.length === 0 ? <p className="text-muted-fg mt-2 text-xs">{t("connections.usageNone")}</p> : (
        <div className="overflow-x-auto">
          <table className="mt-2 w-full text-xs">
            <thead className="text-muted-fg text-left">
              <tr>
                <th className="py-1 font-normal">{t("connections.usageTool")}</th>
                {["Calls", "ErrorsHead", "Ms", "MaxMs", "CatalogMs", "Bytes", "Terminal", "Last"].map((key) => (
                  <th key={key} className="py-1 ps-2 text-right font-normal" title={t(`connections.usageHint.${key}`, { defaultValue: "" }) || undefined}>{t(`connections.usage${key}`)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((u) => (
                <tr key={`${u.source}/${u.tool}`} className="border-line border-t align-top">
                  <td className="py-1 font-mono break-all">
                    {name(u)}
                    {u.errors > 0 && <span className="text-muted-fg block font-sans break-normal">{failures(u)}</span>}
                    {u.cut_calls > 0 && <span className="text-muted-fg block font-sans break-normal">{t("connections.usageCut", { calls: count(u.cut_calls) })}</span>}
                  </td>
                  <td className="py-1 ps-2 text-right tabular-nums">{count(u.calls)}</td>
                  <td className={cx("py-1 ps-2 text-right tabular-nums", u.errors > 0 && "text-failed")}>{count(u.errors)}</td>
                  {u.waits
                    ? <td colSpan={2} className="text-muted-fg py-1 ps-2 text-right">{t("connections.usageWaits")}</td>
                    : <>
                      <td className="py-1 ps-2 text-right tabular-nums">{count(u.avg_ms)}</td>
                      <td className="py-1 ps-2 text-right tabular-nums">{count(u.max_ms)}</td>
                    </>}
                  <td className="py-1 ps-2 text-right tabular-nums">{count(u.avg_catalog_ms)}</td>
                  <td className="py-1 ps-2 text-right whitespace-nowrap tabular-nums" title={u.max_bytes == null ? undefined : t("connections.usageMaxBytes", { size: bytes(u.max_bytes) })}>
                    {u.avg_bytes == null ? "–" : bytes(u.avg_bytes)}
                  </td>
                  <td className="py-1 ps-2 text-right tabular-nums">{count(u.terminal_calls)}</td>
                  <td className="py-1 ps-2 text-right whitespace-nowrap tabular-nums" title={dateTime(u.last_at)}>{relative(u.last_at, now)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Disclosure>
  );
}

/** Servidores configurados nas CLIs que podem virar conexões; o daemon não copia segredo escrito ali. */
export function ConnectionImportDialog({ open, onClose, existing }: { open: boolean; onClose: () => void; existing: Connection[] }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const candidates = useConnectionCandidates(open);
  const [picked, setPicked] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  useEffect(() => {
    if (open) {
      setPicked([]);
      setErrors([]);
    }
  }, [open]);
  const key = (c: ConnectionCandidate) => `${c.origin}\n${c.source_name}`;
  const importable = (candidates.data ?? []).filter((c) => !c.duplicate_of && !existing.some((e) => e.name === c.connection.name));
  // Depois de uma falha, as que já entraram saem da conta: o botão diz só o que ainda vai importar.
  const chosen = importable.filter((c) => picked.includes(key(c)));

  const run = async () => {
    setBusy(true);
    const failed: string[] = [];
    for (const c of chosen) {
      try {
        await api.createConnection(c.connection);
      } catch (e) {
        failed.push(`${c.source_name}: ${e instanceof Error ? e.message : ""}`);
      }
    }
    setBusy(false);
    void qc.invalidateQueries({ queryKey: ["connections"] });
    setErrors(failed);
    if (failed.length === 0) onClose();
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-md max-h-[calc(100dvh-2rem)] gap-4 overflow-y-auto">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("connections.importTitle")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("connections.importDescription")}</DialogDescription>
        </div>
        <div className="flex justify-end">
          <Button aria-label={t("connections.reload")} title={t("connections.reload")} onClick={() => void candidates.refetch()} disabled={candidates.isFetching}>
            <RefreshCwIcon aria-hidden className={cx("size-4", candidates.isFetching && "animate-spin motion-reduce:animate-none")} />
          </Button>
        </div>
        {candidates.isError && <p role="alert" className="text-failed text-sm">{candidates.error.message}</p>}
        {candidates.isSuccess && candidates.data.length === 0 && <p className="text-muted-fg text-sm">{t("connections.importNone")}</p>}
        <ul aria-label={t("connections.importList")} className="flex flex-col gap-2">
          {(candidates.data ?? []).map((c) => {
            const done = c.duplicate_of ?? (existing.some((e) => e.name === c.connection.name) ? c.connection.name : null);
            const checked = done === null && picked.includes(key(c));
            return (
              <li key={key(c)} className="border-line flex items-start gap-2 rounded-lg border p-2 text-sm">
                <Checkbox
                  aria-label={c.source_name}
                  checked={checked}
                  disabled={done !== null}
                  onCheckedChange={(v) => setPicked((p) => (v === true ? [...p, key(c)] : p.filter((x) => x !== key(c))))}
                  className="mt-0.5"
                >
                  <CheckboxIndicator>
                    <CheckIcon aria-hidden="true" />
                  </CheckboxIndicator>
                </Checkbox>
                <div className="flex min-w-0 flex-col gap-0.5">
                  <span>
                    <span className="font-mono">{c.source_name}</span>
                    <span className="text-muted-fg text-xs"> · {c.origin}</span>
                  </span>
                  <code className="text-muted-fg font-mono text-xs break-all">
                    {c.connection.transport.kind === "http" ? c.connection.transport.url : joinCommand(c.connection.transport.command)}
                  </code>
                  {done && <span className="text-muted-fg text-xs">{t("connections.importDone", { name: done })}</span>}
                  {c.warnings?.map((w) => (
                    <span key={w} className="text-failed text-xs">{w}</span>
                  ))}
                </div>
              </li>
            );
          })}
        </ul>
        {errors.map((e) => (
          <p key={e} role="alert" className="text-failed text-sm break-words">{e}</p>
        ))}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("connections.cancel")}</DialogClose>
          <Button
            onClick={() => void run()} disabled={busy || chosen.length === 0}
            className="bg-primary text-primary-fg border-primary"
          >
            {t("connections.importPicked", { count: chosen.length })}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
