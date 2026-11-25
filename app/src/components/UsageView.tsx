import { useMemo } from "react";
import { calendarWeeks } from "@/lib/usage-calendar";
import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import {
  Menu, MenuContent, MenuGroupLabel, MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger,
} from "@ui-sdk/react/menu";
import { Button } from "@ui-sdk/react/button";
import { ChartColumnIcon, DownloadIcon, ListIcon, RefreshCwIcon, TableIcon } from "lucide-react";
import type { Project, UsageRow } from "@/api";
import { useProjects, useSystem, useUsage } from "@/lib/daemon";
import { Meter, MeterIndicator, MeterLabel, MeterTrack } from "@ui-sdk/react/meter";
import { count, cost, money } from "@/lib/format";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useScanSessions } from "@/lib/sessions";
import {
  DEFAULT_MODEL,
  NO_PROJECT,
  OTHER,
  USAGE_GROUPS,
  USAGE_METRICS,
  USAGE_PERIODS,
  USAGE_SOURCES,
  summarizeUsage,
  type UsageGroup,
  type UsageMetric,
  type UsagePeriod,
  type UsageSource,
} from "@/lib/usage";
import {
  CSV_SEPARATORS,
  csvFileName,
  dailyCsv,
  defaultCsvSeparator,
  detailedCsv,
  type CsvSeparator,
} from "@/lib/usage-csv";
import { cx } from "@/lib/cx";
import { ToolUsagePanel } from "./ToolUsagePanel";
import { UsageLimitsPanel } from "./UsageLimits";
import i18n from "@/lib/i18n";

type UsagePrefs = {
  period: UsagePeriod;
  group: UsageGroup;
  metric: UsageMetric;
  source: UsageSource;
  csvSeparator?: CsvSeparator;
};
const DEFAULT_PREFS: UsagePrefs = { period: 30, group: "project", metric: "cost", source: "tasks" };

function validPrefs(value: Partial<UsagePrefs>): UsagePrefs {
  return {
    period: USAGE_PERIODS.includes(value.period as UsagePeriod) ? value.period! : DEFAULT_PREFS.period,
    group: USAGE_GROUPS.includes(value.group as UsageGroup) ? value.group! : DEFAULT_PREFS.group,
    metric: USAGE_METRICS.includes(value.metric as UsageMetric) ? value.metric! : DEFAULT_PREFS.metric,
    source: USAGE_SOURCES.includes(value.source as UsageSource) ? value.source! : DEFAULT_PREFS.source,
    csvSeparator: CSV_SEPARATORS.includes(value.csvSeparator as CsvSeparator) ? value.csvSeparator : undefined,
  };
}

export function UsageView() {
  const { t } = useTranslation();
  const [saved, setSaved] = usePersistentState<Partial<UsagePrefs>>("av.usage", DEFAULT_PREFS);
  const prefs = validPrefs(saved ?? {});
  const set = (patch: Partial<UsagePrefs>) => setSaved({ ...prefs, ...patch });
  const usage = useUsage(prefs.period, prefs.source);
  const scan = useScanSessions();
  // Nas sessões, a contagem é de sessões ativas no dia; com as duas origens, soma tudo.
  const countLabel = t(`usage.count.${prefs.source}`);
  const system = useSystem(true).data;
  const dailyMax = system?.limits.max_daily_cost ?? null;
  const spent = system?.spent_last_day ?? 0;
  const projects = useProjects().data ?? [];
  const summary = useMemo(
    () => summarizeUsage(usage.data ?? [], projects, prefs.group, prefs.metric, prefs.period, new Date()),
    [usage.data, projects, prefs.group, prefs.metric, prefs.period],
  );
  const label = (key: string, text: string) =>
    key === OTHER ? t("usage.other") : key === NO_PROJECT ? t("usage.noProject") : key === DEFAULT_MODEL ? t("usage.defaultModel") : text;
  const metricText = (value: number) => (prefs.metric === "cost" ? money(value) : count(value));
  const max = Math.max(0, ...summary.days.map((d) => d.total));
  const { totals } = summary;
  const dayFormat = new Intl.DateTimeFormat(i18n.resolvedLanguage, { day: "numeric", month: "short" });
  const dayLabel = (day: string) => dayFormat.format(new Date(`${day}T12:00:00`));
  const hours = totals.duration / 3600;

  return (
    <section className="flex min-h-0 flex-col gap-6 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <ChartColumnIcon aria-hidden className="text-muted-fg size-5" /> {t("usage.title")}
          </h1>
          <p className="text-muted-fg text-sm">{t("usage.subtitle")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <Segmented label={t("usage.source")} value={prefs.source}
            options={USAGE_SOURCES.map((s) => [s, t(`usage.source.${s}`)])}
            onChange={(v) => set({ source: v as UsageSource })} />
          {prefs.source !== "tasks" && (
            <Button onClick={() => scan.mutate()} disabled={scan.isPending}>
              <RefreshCwIcon aria-hidden className={cx(scan.isPending && "animate-spin")} /> {t("usage.scanSessions")}
            </Button>
          )}
          <Segmented label={t("usage.period")} value={String(prefs.period)}
            options={USAGE_PERIODS.map((p) => [String(p), t("usage.days", { count: p })])}
            onChange={(v) => set({ period: Number(v) as UsagePeriod })} />
          <Segmented label={t("usage.groupBy")} value={prefs.group}
            options={USAGE_GROUPS.map((g) => [g, t(`usage.group.${g}`)])}
            onChange={(v) => set({ group: v as UsageGroup })} />
          <Segmented label={t("usage.metric")} value={prefs.metric}
            options={USAGE_METRICS.map((m) => [m, t(`usage.metric.${m}`)])}
            onChange={(v) => set({ metric: v as UsageMetric })} />
          <CsvMenu rows={usage.data ?? []} projects={projects} group={prefs.group} period={prefs.period} label={label}
            separator={prefs.csvSeparator ?? defaultCsvSeparator(i18n.resolvedLanguage)}
            onSeparatorChange={(csvSeparator) => set({ csvSeparator })} />
        </div>
      </header>

      {usage.isError && <p role="alert" className="text-failed text-sm">{t("usage.error")}</p>}
      {scan.isError && <p role="alert" className="text-failed text-sm">{t("usage.scanError")}</p>}

      {dailyMax != null && (
        <Meter value={Math.min(spent, dailyMax)} max={dailyMax} format={{ style: "currency", currency: "USD" }} className="flex max-w-md flex-col gap-1">
          <span className="flex justify-between text-sm">
            <MeterLabel>{t("usage.dailyCap")}</MeterLabel>
            <span className={cx("tabular-nums", spent >= dailyMax && "text-failed")}>
              {t("usage.dailyCapValue", { spent: money(spent), max: money(dailyMax) })}
            </span>
          </span>
          <MeterTrack className="bg-muted h-2 overflow-hidden rounded-pill">
            <MeterIndicator className={cx("h-full", spent >= dailyMax ? "bg-failed" : "bg-primary")} />
          </MeterTrack>
        </Meter>
      )}

      <dl aria-label={t("usage.totals")} className="grid grid-cols-2 gap-3 md:grid-cols-5">
        <Stat label={t("usage.totalCost")} value={money(totals.cost)} />
        <Stat label={countLabel} value={count(totals.tasks)} />
        <Stat label={t("usage.failureRate")}
          value={totals.tasks ? `${Math.round((totals.failed / totals.tasks) * 100)}%` : "—"} />
        <Stat label={t("usage.tokens")} value={totals.tokensIn + totals.tokensOut > 0
          ? t("usage.tokensValue", { input: count(totals.tokensIn), output: count(totals.tokensOut) })
          : "—"} />
        <Stat label={t("usage.runtime")} value={t("usage.hours", { value: hours.toLocaleString(i18n.resolvedLanguage, { maximumFractionDigits: 1 }) })} />
        {totals.apiEquivalent > 0 && (
          <Stat label={t("usage.apiEquivalent")} value={t("usage.apiEquivalentValue", { cost: money(totals.apiEquivalent) })} />
        )}
      </dl>

      <div className="max-w-xl">
        <UsageLimitsPanel />
      </div>

      <figure className="border-line flex flex-col gap-3 rounded-lg border p-4">
        <figcaption className="text-sm font-medium">
          {t(prefs.metric === "cost" ? "usage.chart.cost" : "usage.chart.tasks")}
        </figcaption>
        {max === 0 ? (
          <p className="text-muted-fg py-8 text-center text-sm">{t("usage.empty")}</p>
        ) : (
          <>
            <ol aria-label={t("usage.chart.days")} className="flex h-48 items-end gap-px">
              {summary.days.map((day) => (
                <li key={day.day} className="flex h-full min-w-0 flex-1 flex-col justify-end"
                  title={`${dayLabel(day.day)}: ${metricText(day.total)}`}
                  aria-label={`${dayLabel(day.day)}: ${metricText(day.total)}`}>
                  <div className="flex flex-col-reverse overflow-hidden rounded-t-sm" style={{ height: `${(day.total / max) * 100}%` }}>
                    {day.parts.map((part, i) => part > 0 && (
                      <span key={i} data-series={i + 1} className="bg-series block" style={{ height: `${(part / day.total) * 100}%` }} />
                    ))}
                  </div>
                </li>
              ))}
            </ol>
            <div className="text-muted-fg flex justify-between text-xs" aria-hidden>
              <span>{dayLabel(summary.days[0].day)}</span>
              <span>{dayLabel(summary.days[summary.days.length - 1].day)}</span>
            </div>
            <ul aria-label={t("usage.legend")} className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
              {summary.legend.map((entry) => (
                <li key={entry.key} className="flex items-center gap-1.5">
                  <span aria-hidden data-series={entry.series} className="bg-series size-2.5 rounded-pill" />
                  {label(entry.key, entry.label)}
                </li>
              ))}
            </ul>
          </>
        )}
      </figure>

      {max > 0 && <ActivityCalendar days={summary.days} format={metricText} dayLabel={dayLabel} />}

      {summary.groups.length > 0 && (
        <table className="w-full text-sm">
          <caption className="sr-only">{t("usage.table", { group: t(`usage.group.${prefs.group}`) })}</caption>
          <thead className="text-muted-fg text-left text-xs">
            <tr className="border-line border-b">
              <th className="py-2 font-medium">{t(`usage.group.${prefs.group}`)}</th>
              <th className="py-2 text-right font-medium">{countLabel}</th>
              <th className="py-2 text-right font-medium">{t("usage.failed")}</th>
              <th className="py-2 text-right font-medium">{t("usage.metric.cost")}</th>
              <th className="py-2 text-right font-medium">{t("usage.avgCost")}</th>
            </tr>
          </thead>
          <tbody>
            {summary.groups.map((group) => (
              <tr key={group.key} className="border-line border-b">
                <td className="py-2">
                  <span className="flex items-center gap-2">
                    <span aria-hidden data-series={group.series} className="bg-series size-2.5 shrink-0 rounded-pill" />
                    <span className={cx("truncate", group.key.startsWith("\u0000") && "text-muted-fg")}>{label(group.key, group.label)}</span>
                  </span>
                </td>
                <td className="py-2 text-right tabular-nums">{count(group.tasks)}</td>
                <td className={cx("py-2 text-right tabular-nums", group.failed > 0 && "text-failed")}>{count(group.failed)}</td>
                <td className="py-2 text-right tabular-nums">{money(group.cost)}</td>
                <td className="py-2 text-right tabular-nums">{group.tasks ? cost(group.cost / group.tasks) : "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <ToolUsagePanel days={prefs.period} />
    </section>
  );
}

type CsvKind = "daily" | "detailed";

function CsvMenu({ rows, projects, group, period, separator, label, onSeparatorChange }: {
  rows: UsageRow[];
  projects: Project[];
  group: UsageGroup;
  period: UsagePeriod;
  separator: CsvSeparator;
  label: (key: string, text: string) => string;
  onSeparatorChange: (separator: CsvSeparator) => void;
}) {
  const { t } = useTranslation();
  const download = (kind: CsvKind) => {
    const today = new Date();
    const csv = kind === "detailed"
      ? detailedCsv(rows, projects, separator)
      : dailyCsv(rows, {
        projects, group, period, today, separator, label,
        headers: {
          day: t("usage.csv.day"), group: t(`usage.group.${group}`), tasks: t("usage.metric.tasks"),
          failed: t("usage.failed"), cost: t("usage.csv.cost"), hours: t("usage.csv.hours"),
        },
      });
    const url = URL.createObjectURL(new Blob([csv], { type: "text/csv;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = csvFileName(today);
    link.click();
    URL.revokeObjectURL(url);
  };
  return (
    <Menu onAction={(value) => download(value as CsvKind)}>
      <MenuTrigger>
        <DownloadIcon aria-hidden /> {t("usage.csv.menu")}
      </MenuTrigger>
      <MenuContent className="min-w-64">
        <MenuItem value="daily">
          <TableIcon aria-hidden className="size-3.5" />
          {t("usage.csv.daily")}
        </MenuItem>
        <MenuItem value="detailed">
          <ListIcon aria-hidden className="size-3.5" />
          {t("usage.csv.detailed")}
        </MenuItem>
        <MenuSeparator />
        <MenuRadioGroup value={separator} onValueChange={(v) => v && onSeparatorChange(v as CsvSeparator)}>
          <MenuGroupLabel>{t("usage.csv.separator")}</MenuGroupLabel>
          {CSV_SEPARATORS.map((s) => (
            <MenuRadioItem key={s} value={s}>
              <MenuItemIndicator />
              {t(`usage.csv.${s}`)}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="border-line rounded-lg border px-4 py-3">
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className="text-lg font-semibold tabular-nums">{value}</dd>
    </div>
  );
}

function Segmented({ label, value, options, onChange }: {
  label: string;
  value: string;
  options: [string, string][];
  onChange: (value: string) => void;
}) {
  return (
    <SegmentedControl aria-label={label} value={value} onValueChange={(v) => v && onChange(v)}>
      <SegmentedControlIndicator />
      {options.map(([v, text]) => <SegmentedControlItem key={v} value={v}>{text}</SegmentedControlItem>)}
    </SegmentedControl>
  );
}

const LEVEL_CLASS = ["bg-muted", "bg-primary/25", "bg-primary/50", "bg-primary/75", "bg-primary"] as const;

/** Calendário de atividade: uma coluna por semana, uma linha por dia da semana, cor pelo volume do dia. */
function ActivityCalendar({ days, format, dayLabel }: {
  days: { day: string; total: number }[];
  format: (value: number) => string;
  dayLabel: (day: string) => string;
}) {
  const { t } = useTranslation();
  const weeks = calendarWeeks(days);
  const busiest = days.reduce((best, d) => (d.total > best.total ? d : best), days[0]);
  return (
    <figure className="flex flex-col gap-2">
      <figcaption className="text-sm font-medium">{t("usage.calendar")}</figcaption>
      <div
        role="img"
        aria-label={t("usage.calendarSummary", { day: dayLabel(busiest.day), value: format(busiest.total) })}
        className="flex gap-1 overflow-x-auto"
      >
        {weeks.map((week, w) => (
          <div key={week.find(Boolean)?.day ?? w} className="flex flex-col gap-1">
            {week.map((cell, d) => cell ? (
              <span
                key={cell.day}
                data-level={cell.level}
                title={`${dayLabel(cell.day)}: ${format(cell.total)}`}
                className={cx("size-3 rounded-sm", LEVEL_CLASS[cell.level])}
              />
            ) : <span key={`vazio-${d}`} className="size-3" />)}
          </div>
        ))}
      </div>
    </figure>
  );
}
