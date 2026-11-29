import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, CheckIcon, DownloadIcon, PencilIcon, PlusIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { AGENT_LABEL, api, type Connection, type ConnectionCandidate, type ConnectionToolUsage } from "@/api";
import { ConnectionDialog } from "@/components/settings/ConnectionDialog";
import {
  joinCommand,
  useCliLinks,
  useConnectionCandidates,
  useConnectionUsage,
  useConnections,
  useDeleteConnection,
  useSaveConnection,
  useSetCliLink,
} from "@/lib/connections";
import { cx } from "@/lib/cx";
import { count, dateTime, relative } from "@/lib/format";
import { useQueryClient } from "@tanstack/react-query";

const USAGE_DAYS = 7;

/**
 * Conexões: os servidores MCP que o daemon entrega às tarefas e às sessões do terminal (decisão 0013),
 * com a ligação das CLIs ao `av mcp`, a importação das configurações delas e o uso de cada ferramenta.
 */
export function ConnectionsPanel() {
  const { t } = useTranslation();
  const connections = useConnections();
  const usage = useConnectionUsage(USAGE_DAYS);
  const [editing, setEditing] = useState<Connection | null>(null);
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const list = connections.data ?? [];

  return (
    <section aria-labelledby="connections-title" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id="connections-title" className="text-sm font-medium">{t("connections.title")}</h3>
          <p className="text-muted-fg text-sm">{t("connections.description")}</p>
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

      {connections.isError ? (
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
              onEdit={() => setEditing(c)}
            />
          ))}
        </ul>
      )}

      <UsageBlock usage={usage.data?.usage ?? []} />

      <ConnectionDialog open={creating || editing !== null} editing={editing} onClose={() => { setCreating(false); setEditing(null); }} />
      <ImportDialog open={importing} onClose={() => setImporting(false)} existing={list} />
    </section>
  );
}

function transportText(c: Connection): string {
  return c.transport.kind === "http" ? c.transport.url : joinCommand(c.transport.command);
}

function ConnectionCard({ connection: c, usage, running, onEdit }: {
  connection: Connection;
  usage: ConnectionToolUsage[];
  running: boolean;
  onEdit: () => void;
}) {
  const { t } = useTranslation();
  const save = useSaveConnection();
  const remove = useDeleteConnection();
  const [confirming, setConfirming] = useState(false);
  const calls = usage.reduce((n, u) => n + u.calls, 0);
  const errors = usage.reduce((n, u) => n + u.errors, 0);
  const pills = [
    c.everywhere && t("connections.pill.everywhere"),
    c.terminal && t("connections.pill.terminal"),
    c.transport.kind === "stdio" && running && t("connections.pill.running"),
  ].filter((p): p is string => !!p);

  return (
    <li aria-label={c.name} className={cx("border-line flex flex-col gap-1.5 rounded-lg border p-3", !c.enabled && "opacity-70")}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-sm font-medium">{c.name}</span>
        <span className="text-muted-fg text-xs">{c.transport.kind === "http" ? t("connections.http") : t("connections.stdio")}</span>
        {pills.map((p) => (
          <span key={p} className="bg-muted rounded-pill px-2 py-0.5 text-xs">{p}</span>
        ))}
        <span className="ml-auto flex items-center gap-1">
          <Switch
            aria-label={t("connections.enabledFor", { name: c.name })}
            checked={c.enabled}
            disabled={save.isPending}
            onCheckedChange={(enabled) => void save.mutateAsync({ previous: c.name, input: { ...c, enabled } }).catch(() => {})}
          >
            <SwitchThumb />
          </Switch>
          <Button aria-label={t("connections.edit", { name: c.name })} title={t("connections.edit", { name: c.name })} onClick={onEdit}>
            <PencilIcon aria-hidden className="size-4" />
          </Button>
          {confirming ? (
            <Button
              onClick={() => void remove.mutateAsync(c.name).catch(() => setConfirming(false))}
              className="text-failed"
            >
              {t("connections.confirmDelete")}
            </Button>
          ) : (
            <Button aria-label={t("connections.delete", { name: c.name })} title={t("connections.delete", { name: c.name })} onClick={() => setConfirming(true)}>
              <Trash2Icon aria-hidden className="size-4" />
            </Button>
          )}
        </span>
      </div>
      {c.description && <p className="text-sm">{c.description}</p>}
      <code className="text-muted-fg font-mono text-xs break-all">{transportText(c)}</code>
      {c.note && (
        <p className="text-failed flex items-start gap-1.5 text-xs">
          <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span>{c.note}</span>
        </p>
      )}
      {calls > 0 && (
        <p className="text-muted-fg text-xs tabular-nums">
          {t("connections.usageLine", { calls: count(calls), days: USAGE_DAYS })}
          {errors > 0 && <span className="text-failed"> · {t("connections.usageErrors", { count: errors })}</span>}
        </p>
      )}
    </li>
  );
}

/** Ligar as CLIs ao `av mcp`: depois disso, as sessões do terminal recebem as conexões marcadas para ele. */
function CliLinksBlock() {
  const { t } = useTranslation();
  const links = useCliLinks();
  const set = useSetCliLink();
  const [error, setError] = useState<string | null>(null);
  const toggle = async (agent: keyof typeof AGENT_LABEL, on: boolean) => {
    setError(null);
    try {
      await set.mutateAsync({ agent, on });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("connections.cliError"));
    }
  };
  return (
    <section aria-labelledby="cli-links-title" className="border-line flex flex-col gap-2 rounded-lg border p-3">
      <div className="flex flex-col gap-0.5">
        <h4 id="cli-links-title" className="text-sm font-medium">{t("connections.clis")}</h4>
        <p className="text-muted-fg text-xs">{t("connections.clisHint")}</p>
      </div>
      {links.isError && <p role="alert" className="text-failed text-sm">{links.error.message}</p>}
      {links.data && !links.data.av && <p role="alert" className="text-failed text-sm">{t("connections.noAv")}</p>}
      <ul aria-label={t("connections.clis")} className="flex flex-col gap-1.5">
        {(links.data?.clis ?? []).map((cli) => (
          <li key={cli.agent} className="flex flex-wrap items-center gap-2 text-sm">
            <span className="w-28 shrink-0">{AGENT_LABEL[cli.agent]}</span>
            <span className={cx("text-xs", cli.linked ? "text-completed" : "text-muted-fg")}>
              {cli.linked ? t("connections.linked") : cli.available ? t("connections.notLinked") : t("connections.cliMissing")}
            </span>
            <Button
              className="ml-auto"
              disabled={set.isPending || (!cli.available && !cli.linked) || !links.data?.av}
              onClick={() => void toggle(cli.agent, !cli.linked)}
            >
              {cli.linked ? t("connections.unlink", { cli: AGENT_LABEL[cli.agent] }) : t("connections.link", { cli: AGENT_LABEL[cli.agent] })}
            </Button>
          </li>
        ))}
      </ul>
      {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
    </section>
  );
}

function UsageBlock({ usage }: { usage: ConnectionToolUsage[] }) {
  const { t } = useTranslation();
  const now = Date.now();
  if (usage.length === 0) return null;
  return (
    <details className="border-line rounded-lg border p-3">
      <summary className="cursor-pointer text-sm font-medium">{t("connections.usageTitle", { days: USAGE_DAYS })}</summary>
      <table className="mt-2 w-full text-xs">
        <thead className="text-muted-fg text-left">
          <tr>
            <th className="py-1 font-normal">{t("connections.usageTool")}</th>
            <th className="py-1 text-right font-normal">{t("connections.usageCalls")}</th>
            <th className="py-1 text-right font-normal">{t("connections.usageErrorsHead")}</th>
            <th className="py-1 text-right font-normal">{t("connections.usageMs")}</th>
            <th className="py-1 text-right font-normal">{t("connections.usageTerminal")}</th>
            <th className="py-1 text-right font-normal">{t("connections.usageLast")}</th>
          </tr>
        </thead>
        <tbody>
          {usage.map((u) => (
            <tr key={`${u.source}/${u.tool}`} className="border-line border-t">
              <td className="py-1 font-mono break-all">{u.source} · {u.tool}</td>
              <td className="py-1 text-right tabular-nums">{count(u.calls)}</td>
              <td className={cx("py-1 text-right tabular-nums", u.errors > 0 && "text-failed")}>{count(u.errors)}</td>
              <td className="py-1 text-right tabular-nums">{count(u.avg_ms)}</td>
              <td className="py-1 text-right tabular-nums">{count(u.terminal_calls)}</td>
              <td className="py-1 text-right whitespace-nowrap tabular-nums" title={dateTime(u.last_at)}>{relative(u.last_at, now)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
}

/** Servidores configurados nas CLIs que podem virar conexões; o daemon não copia segredo escrito ali. */
function ImportDialog({ open, onClose, existing }: { open: boolean; onClose: () => void; existing: Connection[] }) {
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

  const run = async () => {
    setBusy(true);
    const failed: string[] = [];
    for (const c of importable.filter((c) => picked.includes(key(c)))) {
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
            const checked = picked.includes(key(c));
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
            disabled={busy || picked.length === 0}
            onClick={() => void run()}
            className="bg-primary text-primary-fg border-primary"
          >
            {t("connections.importPicked", { count: picked.length })}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
