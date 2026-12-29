import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api, type PluginCalls } from "@/api";
import { bytes, count, dateTime, percent } from "@/lib/format";
import { placeName } from "./PluginHealth";

const LIFE = ["start", "crash", "start_failed"] as const;

export function PluginDiagnostics({ id }: { id: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { data, error } = useQuery({
    queryKey: ["plugin-diagnostics", id], queryFn: () => api.pluginDiagnostics(id),
    enabled: open, refetchInterval: open ? 5000 : false, retry: false,
  });
  const life = LIFE.filter((kind) => data?.life?.[kind]);
  return <details onToggle={(e) => setOpen(e.currentTarget.open)} className="rounded-md border border-line p-3">
    <summary className="cursor-pointer font-medium">{t("plugins.diagnostics")}</summary>
    {error && <p role="alert" className="text-failed">{error.message}</p>}
    {data && <div className="mt-3 space-y-2 overflow-auto text-xs tabular-nums">
      {data.protocol && <p>{t("plugins.protocol", data.protocol)} · {data.protocol.capabilities.join(", ")}</p>}
      {data.usage && <p>{t("plugins.usage", { rss: bytes(data.usage.rss_bytes), cpu: count(data.usage.cpu_ms) })}</p>}
      <p>{t("plugins.queue", { pending: count(data.pending), dropped: count(data.dropped) })}</p>
      {!!life.length && <p>{life.map((kind) => t(`plugins.life.${kind}`, { total: count(data.life?.[kind] ?? 0) })).join(" · ")}</p>}
      <CallsTable head={t("plugins.method")} rows={data.methods} wait />
      <CallsTable head={t("plugins.destination")} rows={data.http} name={(name) => placeName(t, name)} />
      {Object.keys(data.versions ?? {}).length > 1 && <CallsTable head={t("plugins.version")} rows={data.versions} />}
      {data.next && <p>{t("plugins.next", { at: dateTime(data.next) })}</p>}
      {!!data.history.length && <h4>{t("plugins.history")}</h4>}
      {data.history.map((run, i) => <p key={i} title={run.delivery_id}>
        {dateTime(run.at)} → {dateTime(run.finished)} · {t("plugins." + run.status)}
      </p>)}
    </div>}
  </details>;
}

/** Microssegundos em milissegundos. Com casas só abaixo de 10: `249,673` se lê como milhares. */
function ms(us: number): string {
  const value = us / 1000;
  return count(value < 10 ? Math.round(value * 10) / 10 : Math.round(value));
}

/** `wait`: quanto do tempo foi esperando o serviço de fora, e quantos pedidos HTTP cada chamada gera. */
function CallsTable({ head, rows = {}, name = (text) => text, wait }: {
  head: string; rows?: Record<string, PluginCalls>; name?: (text: string) => string; wait?: boolean;
}) {
  const { t } = useTranslation();
  const list = Object.entries(rows);
  if (!list.length) return null;
  const columns = ["calls", "errors", "mean", "max", ...(wait ? ["httpCalls", "httpWait"] : [])];
  return <table className="w-full text-right">
    <thead><tr>
      <th scope="col" className="p-1 text-left">{head}</th>
      {columns.map((k) => <th scope="col" className="p-1" key={k} title={k.startsWith("http") ? t("plugins.soloHint") : undefined}>{t("plugins." + k)}</th>)}
    </tr></thead>
    <tbody>{list.map(([key, m]) => <tr key={key} className="border-t border-line">
      <th scope="row" className="p-1 text-left font-normal">{name(key)}</th><td>{count(m.count)}</td><td>{count(m.errors)}</td>
      <td>{m.count ? ms(m.total_us / m.count) : "–"}</td><td>{ms(m.max_us)}</td>
      {wait && <td>{m.solo ? count(Math.round((m.http_calls ?? 0) / m.solo * 10) / 10) : "–"}</td>}
      {wait && <td>{m.solo_us ? percent((m.http_us ?? 0) / m.solo_us * 100) : "–"}</td>}
    </tr>)}</tbody>
  </table>;
}
