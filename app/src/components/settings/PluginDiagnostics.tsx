import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api";
import { bytes, count, dateTime } from "@/lib/format";

export function PluginDiagnostics({ id }: { id: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { data, error } = useQuery({
    queryKey: ["plugin-diagnostics", id], queryFn: () => api.pluginDiagnostics(id),
    enabled: open, refetchInterval: open ? 5000 : false, retry: false,
  });
  return <details onToggle={(e) => setOpen(e.currentTarget.open)} className="rounded-md border border-line p-3">
    <summary className="cursor-pointer font-medium">{t("plugins.diagnostics")}</summary>
    {error && <p role="alert" className="text-failed">{error.message}</p>}
    {data && <div className="mt-3 space-y-2 overflow-auto text-xs tabular-nums">
      {data.protocol && <p>{t("plugins.protocol", data.protocol)} · {data.protocol.capabilities.join(", ")}</p>}
      {data.usage && <p>{t("plugins.usage", { rss: bytes(data.usage.rss_bytes), cpu: count(data.usage.cpu_ms) })}</p>}
      <p>{t("plugins.queue", { pending: count(data.pending), dropped: count(data.dropped) })}</p>
      <table className="w-full text-right">
        <thead><tr>{["method", "calls", "errors", "mean", "max"].map((k) =>
          <th scope="col" className="p-1 first:text-left" key={k}>{t("plugins." + k)}</th>)}</tr></thead>
        <tbody>{Object.entries(data.methods).map(([method, m]) => <tr key={method} className="border-t border-line">
          <th className="p-1 text-left font-normal">{method}</th><td>{count(m.count)}</td><td>{count(m.errors)}</td>
          <td>{m.count ? count(m.total_us / m.count / 1000) : "–"}</td><td>{count(m.max_us / 1000)}</td>
        </tr>)}</tbody>
      </table>
      {data.next && <p>{t("plugins.next", { at: dateTime(data.next) })}</p>}
      {!!data.history.length && <h4>{t("plugins.history")}</h4>}
      {data.history.map((run, i) => <p key={i} title={run.delivery_id}>
        {dateTime(run.at)} → {dateTime(run.finished)} · {t("plugins." + run.status)}
      </p>)}
    </div>}
  </details>;
}
