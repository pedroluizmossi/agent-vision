import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { PluginLimit, PluginProblem, PluginUsage } from "@/api";
import { cx } from "@/lib/cx";
import { count, percent, relative, shortTime } from "@/lib/format";
import { usePluginUsage, useSetPluginUsageDays } from "@/lib/plugins";

const KEEP_DAYS = [0, 7, 30, 90];

/** O nome de um destino: o domínio, ou o serviço local de um plugin que vem com o app. */
export function placeName(t: TFunction, name: string): string {
  if (!name) return t("plugins.place.none");
  return name === "server" || name === "cli" ? t(`plugins.place.${name}`) : name;
}

function limitText(t: TFunction, limit: PluginLimit): string {
  const params = { remaining: count(limit.remaining), limit: count(limit.limit), at: limit.reset_at ? shortTime(limit.reset_at) : "" };
  return t(limit.reset_at ? "plugins.health.limitReset" : "plugins.health.limit", params);
}

function problemText(t: TFunction, problem: PluginProblem): string {
  if (problem.kind === "unstable") return t("plugins.problem.unstable", { crashes: count(problem.crashes) });
  if (problem.kind === "limit_low") return t("plugins.problem.limitLow");
  const text = t(`plugins.problem.${problem.outcome}`);
  const at = relative(problem.at, Date.now());
  return problem.host ? t("plugins.problem.at", { text, place: placeName(t, problem.host), at }) : t("plugins.problem.when", { text, at });
}

/** Como um plugin ligado está, com o motivo. Nada aparece com a medição desligada ou num daemon que não a tem. */
export function PluginHealth({ id }: { id: string }) {
  const report = usePluginUsage().data;
  const usage = report?.plugins.find((p) => p.plugin === id);
  return report && report.keep_days > 0 && usage ? <Health usage={usage} /> : null;
}

function Health({ usage }: { usage: PluginUsage }) {
  const { t } = useTranslation();
  const { health, problem, origins, requests } = usage;
  const limit = usage.limits[0];
  const main = origins[0];
  const share = main && requests > 0 && main.origin !== "system" ? percent((main.calls / requests) * 100) : null;
  return (
    <div role="group" aria-label={t("plugins.health.label")} data-health={health} className="flex flex-col gap-0.5 text-xs">
      <p className={cx("flex items-baseline gap-1.5 font-medium",
        health === "attention" ? "text-waiting" : health === "stopped" ? "text-failed" : health === "ok" ? "text-fg" : "text-muted-fg")}>
        <span aria-hidden className="rounded-pill size-1.5 shrink-0 self-center bg-current" />
        {t(`plugins.health.${health}`)}
      </p>
      {problem && <p className="break-words">{problemText(t, problem)}</p>}
      {limit && <p className="text-muted-fg tabular-nums">{limitText(t, limit)}</p>}
      {usage.paused_until && <p>{t("plugins.health.paused", { at: shortTime(usage.paused_until) })}</p>}
      {requests > 0 && (
        <p className="text-muted-fg tabular-nums">
          {t("plugins.health.requests", { requests: count(requests) })}
          {share && main && ` · ${t("plugins.health.share", { share, origin: t(`plugins.origin.${main.origin}`) })}`}
        </p>
      )}
      {usage.failures.length > 0 && (
        <p className="text-muted-fg tabular-nums">
          {t("plugins.health.failures", { list: usage.failures.map((f) => `${t(`plugins.outcome.${f.outcome}`)} (${count(f.calls)})`).join(", ") })}
        </p>
      )}
    </div>
  );
}

/** Por quantos dias o daemon guarda as contagens; 0 desliga e apaga. */
export function PluginUsageDays() {
  const { t } = useTranslation();
  const report = usePluginUsage().data;
  const save = useSetPluginUsageDays();
  if (!report) return null;
  const days = [...new Set([...KEEP_DAYS, report.keep_days])].sort((a, b) => a - b);
  const items = days.map((n) => ({ value: String(n), label: n === 0 ? t("plugins.keep.off") : t("plugins.keep.days", { count: n }) }));
  return (
    <div className="border-line flex flex-col gap-1 border-t pt-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span id="plugins-keep" className="text-sm font-medium">{t("plugins.keep.label")}</span>
        <Select items={items} value={String(report.keep_days)} disabled={save.isPending} onValueChange={(value) => value !== null && save.mutate(Number(value))}>
          <SelectTrigger aria-labelledby="plugins-keep" className="w-36"><SelectValue /></SelectTrigger>
          <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
      </div>
      <p className="text-muted-fg text-xs">{t("plugins.keep.hint")}</p>
      {save.error && <p role="alert" className="text-failed text-xs">{save.error.message}</p>}
    </div>
  );
}
