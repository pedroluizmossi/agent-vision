import { useScope } from "@/lib/workspaces";
import { projectOf } from "@/lib/projects";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import {
  Menu, MenuContent, MenuGroupLabel, MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger,
} from "@ui-sdk/react/menu";
import { Button } from "@ui-sdk/react/button";
import { ChartColumnIcon, DownloadIcon, ListIcon, RefreshCwIcon, TableIcon, AlertTriangleIcon } from "lucide-react";
import type { Project, UsageRow } from "@/api";
import { useHealth, useProjects, useSystem, useUsage } from "@/lib/daemon";
import { spending } from "@/lib/system-diagnostics";
import { Meter, MeterIndicator, MeterLabel, MeterTrack } from "@ui-sdk/react/meter";
import type { TFunction } from "i18next";
import { count, money, percent } from "@/lib/format";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useCostDisplay } from "@/lib/cost";
import { useScanSessions } from "@/lib/sessions";
import {
  isDefaultModel,
  NO_PROJECT,
  OTHER,
  USAGE_FETCH_DAYS,
  USAGE_GROUPS,
  USAGE_METRICS,
  USAGE_PERIODS,
  USAGE_SOURCES,
  change,
  dailyTotals,
  rowsInPeriod,
  sumUsage,
  shownTotal,
  shownTotalApprox,
  summarizeUsage,
  unpricedModels,
  type UsageGroup,
  type UsageMetric,
  type UsagePeriod,
  type UsageSource,
  type UsageTotals,
} from "@/lib/usage";
import { changeText, compact, formatMetric, hoursText } from "@/lib/usage-format";
import {
  CSV_SEPARATORS,
  csvFileName,
  dailyCsv,
  defaultCsvSeparator,
  detailedCsv,
  type CsvSeparator,
} from "@/lib/usage-csv";
import { cx } from "@/lib/cx";
import { CostliestTasks } from "./CostliestTasks";
import { HourHeatmap } from "./HourHeatmap";
import { ToolUsagePanel } from "./ToolUsagePanel";
import { UsageCalendar } from "./UsageCalendar";
import { UsageChart } from "./UsageChart";
import { UsageForecastPanel } from "./UsageForecastPanel";
import { UsageAttemptsPanel } from "./UsageAttemptsPanel";
import { UsageHistoryActions } from "./UsageHistoryActions";
import { UsageWorkPanel } from "./UsageWorkPanel";
import { useUserSettings } from "@/lib/settings-context";
import { UsageLimitsPanel } from "./UsageLimits";
import { UsageTable } from "./UsageTable";
import i18n from "@/lib/i18n";

type UsagePrefs = {
  period: UsagePeriod;
  group: UsageGroup;
  metric: UsageMetric;
  source: UsageSource;
  csvSeparator?: CsvSeparator;
};
const DEFAULT_PREFS: UsagePrefs = { period: 30, group: "project", metric: "cost", source: "tasks" };
const EMPTY: UsageRow[] = [];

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
  const settings = useUserSettings();
  // Séries escondidas e em destaque pela legenda; valem para o agrupamento atual.
  const [hidden, setHidden] = useState<ReadonlySet<number>>(new Set());
  const [focus, setFocus] = useState<number | null>(null);
  const set = (patch: Partial<UsagePrefs>) => {
    if (patch.group !== undefined || patch.source !== undefined || patch.period !== undefined || patch.metric !== undefined) {
      setHidden(new Set());
    }
    setSaved({ ...prefs, ...patch });
  };
  // Um ano de uma vez: o período, o anterior (para comparar) e o calendário saem da mesma consulta.
  const usage = useUsage(USAGE_FETCH_DAYS, prefs.source);
  const scan = useScanSessions();
  // Nas sessões, a contagem é de sessões ativas no dia; com as duas origens, soma tudo.
  const countLabel = t(`usage.count.${prefs.source}`);
  // Sessões e diário não têm falhas; só as tarefas abrem uma tela própria.
  const sessionsOnly = prefs.source === "sessions" || prefs.source === "journal";
  const system = useSystem(true).data;
  // O gasto muda a toda hora: vem do `/health`, relido no intervalo; o teto, do `/system`. Sem leitura, a barra
  // diz que está indisponível em vez de mostrar zero.
  const daily = spending(useHealth(true).data, system);
  const dailyMax = system?.limits.max_daily_cost ?? null;
  const spent = daily.kind === "capped" || daily.kind === "uncapped" ? daily.spent : 0;
  const projects = useProjects().data ?? [];
  const scope = useScope();
  const global = !scope.param;
  const all = scope.param ? (usage.data ?? EMPTY).filter(row => scope.includes(projectOf(row.cwd, projects)?.id)) : usage.data ?? EMPTY;
  const costMode = useCostDisplay();
  const { current, previous, summary, calendar } = useMemo(() => {
    const today = new Date();
    const current = rowsInPeriod(all, prefs.period, today);
    return {
      current,
      previous: sumUsage(rowsInPeriod(all, prefs.period, today, 1)),
      summary: summarizeUsage(current, projects, prefs.group, prefs.metric, prefs.period, today, costMode),
      calendar: dailyTotals(all, prefs.metric, USAGE_FETCH_DAYS, today, costMode),
    };
  }, [all, projects, prefs.group, prefs.metric, prefs.period, costMode]);
  const label = (key: string, text: string) =>
    key === OTHER ? t("usage.other")
      : key === NO_PROJECT ? t("usage.noProject")
      : isDefaultModel(key) ? (text ? t("usage.defaultModelOf", { agent: text }) : t("usage.defaultModel"))
      : text;
  const metricText = (value: number) => formatMetric(value, prefs.metric, t);
  const { totals } = summary;
  const unpriced = useMemo(() => unpricedModels(current), [current]);
  const dayFormat = new Intl.DateTimeFormat(i18n.resolvedLanguage, { day: "numeric", month: "short" });
  const dayLabel = (day: string) => dayFormat.format(new Date(`${day}T12:00:00`));
  const vs = (now: number, before: number) => changeText(change(now, before));
  const failureRate = (x: UsageTotals) => (x.tasks ? x.failed / x.tasks : 0);
  const tokens = (x: UsageTotals) => x.tokensIn + x.tokensOut;
  const toggle = (series: number) => setHidden((old) => {
    const next = new Set(old);
    if (!next.delete(series)) next.add(series);
    return next;
  });

  return (
    <section className="flex min-h-0 flex-col gap-6 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <ChartColumnIcon aria-hidden className="text-muted-fg size-5" /> {t("usage.title")}
          </h1>
          <p className="text-muted-fg text-sm">{t(global ? "usage.subtitle" : "usage.scoped")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <Segmented label={t("usage.source")} value={prefs.source}
            options={USAGE_SOURCES.map((s) => [s, t(`usage.source.${s}`)])}
            onChange={(v) => set({ source: v as UsageSource })} />
          {(prefs.source === "sessions" || prefs.source === "all") && (
            <Button onClick={() => scan.start.mutate(undefined)} disabled={scan.running}>
              <RefreshCwIcon aria-hidden className={cx(scan.running && "animate-spin")} /> {t("usage.scanSessions")}
            </Button>
          )}
          <Segmented label={t("usage.period")} value={String(prefs.period)}
            options={USAGE_PERIODS.map((p) => [String(p), t("usage.days", { count: p })])}
            onChange={(v) => set({ period: Number(v) as UsagePeriod })} />
          <CsvMenu rows={current} projects={projects} group={prefs.group} period={prefs.period} label={label}
            separator={prefs.csvSeparator ?? defaultCsvSeparator(i18n.resolvedLanguage)}
            onSeparatorChange={(csvSeparator) => set({ csvSeparator })} />
        </div>
      </header>

      {usage.isError && <p role="alert" className="text-failed text-sm">{t("usage.error")}</p>}
      {scan.failed && <p role="alert" className="text-failed text-sm">{t("usage.scanError")}</p>}

      {totals.unpricedTokens > 0 && (
        <p role="status" className="border-line bg-muted flex items-start gap-2 rounded-md border px-3 py-2 text-sm">
          <AlertTriangleIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
          <span>
            {t("usage.unpriced", {
              tokens: compact(totals.unpricedTokens),
              models: unpriced.map((m) => m || t("usage.defaultModel")).join(", "),
            })}
          </span>
        </p>
      )}

      <dl aria-label={t("usage.totals")} className="grid grid-cols-[repeat(auto-fit,minmax(11rem,1fr))] gap-3">
        {/* O custo segue Configurações → Geral → Custo mostrado: com o equivalente em API, soma as assinaturas. */}
        <Stat label={t("usage.totalCost")}
          value={`${shownTotalApprox(totals, costMode) ? "~" : ""}${money(shownTotal(totals, costMode))}`}
          detail={costMode === "equivalent" && totals.apiEquivalent > 0
            ? t("usage.includesApi", { cost: money(totals.apiEquivalent) })
            : totals.estimated > 0 ? t("usage.estimatedPart", { cost: money(totals.estimated) }) : undefined}
          change={vs(shownTotal(totals, costMode), shownTotal(previous, costMode))} days={prefs.period} />
        <Stat label={countLabel} value={count(totals.tasks)} change={vs(totals.tasks, previous.tasks)} days={prefs.period} />
        {!sessionsOnly && (
          <Stat label={t("usage.failureRate")}
            value={totals.tasks ? percent(Math.round(failureRate(totals) * 100)) : "—"}
            detail={totals.failed > 0 ? t("usage.failedCount", { count: totals.failed }) : undefined}
            change={previous.tasks && totals.tasks ? pointsText(failureRate(totals) - failureRate(previous), t) : null}
            days={prefs.period} />
        )}
        <Stat label={t("usage.metric.tokens")}
          value={tokens(totals) > 0 ? compact(tokens(totals)) : "—"}
          detail={tokens(totals) > 0
            ? t("usage.tokensDetail", { input: count(totals.tokensIn), output: count(totals.tokensOut) })
            : undefined}
          change={vs(tokens(totals), tokens(previous))} days={prefs.period} />
        <Stat label={t("usage.runtime")} value={hoursText(totals.duration / 3600, t)}
          change={vs(totals.duration, previous.duration)} days={prefs.period} />
        {costMode === "spent" && totals.apiEquivalent > 0 && (
          <Stat label={t("usage.apiEquivalent")} value={t("usage.apiEquivalentValue", { cost: money(totals.apiEquivalent) })}
            change={vs(totals.apiEquivalent, previous.apiEquivalent)} days={prefs.period} />
        )}
      </dl>

      {/* Em telas largas o gráfico estica até a altura da coluna ao lado (limites de várias contas). */}
      <div className={cx("grid gap-6", global && "xl:grid-cols-[minmax(0,1fr)_22rem]")}>
      <UsageChart summary={summary} metric={prefs.metric} hidden={hidden} focus={focus} onFocus={setFocus} onToggle={toggle}
        label={label} dayLabel={dayLabel} cap={global ? dailyMax : null}
        title={t(`usage.chart.${prefs.metric}`, { unit: countLabel })}
        controls={(
          <>
            {/* Rótulo visível em cada controle: lado a lado, os dois pareciam um só. */}
            <span className="flex items-center gap-1.5">
              <span aria-hidden className="text-muted-fg text-xs">{t("usage.groupBy")}</span>
              <Segmented label={t("usage.groupBy")} value={prefs.group}
                options={USAGE_GROUPS.map((g) => [g, t(`usage.group.${g}`)])}
                onChange={(v) => set({ group: v as UsageGroup })} />
            </span>
            <span aria-hidden className="bg-line hidden h-5 w-px sm:block" />
            {/* Com "Tarefas, sessões e diário" as métricas passam da largura do cartão: rola em vez de vazar. */}
            <span className="flex min-w-0 max-w-full items-center gap-1.5">
              <span aria-hidden className="text-muted-fg shrink-0 text-xs">{t("usage.metric")}</span>
              <Segmented scroll label={t("usage.metric")} value={prefs.metric}
                options={USAGE_METRICS.map((m) => [m, m === "tasks" ? countLabel : t(`usage.metric.${m}`)])}
                onChange={(v) => set({ metric: v as UsageMetric })} />
            </span>
          </>
        )} />

      {/* Ao lado do gráfico em telas largas; embaixo dele nas estreitas. */}
      {global && <aside aria-label={t("usage.budget")} className="flex min-w-0 flex-col gap-4">
        <UsageForecastPanel source={prefs.source} dayLabel={dayLabel} />
        {dailyMax != null && (
          <div className="flex min-w-0 flex-col">
            <h2 className="text-sm font-semibold">{t("usage.dailyCapTitle")}</h2>
            <Meter value={Math.min(spent, dailyMax)} max={dailyMax} format={{ style: "currency", currency: "USD" }}
              className="border-line mt-2 flex flex-col gap-2 rounded-lg border px-3 py-2">
              <span className="flex justify-between gap-2 text-sm">
                <MeterLabel>{t("usage.dailyCap")}</MeterLabel>
                <span className={cx("tabular-nums", (spent >= dailyMax || daily.kind === "unavailable") && "text-failed")}>
                  {daily.kind === "unavailable"
                    ? t("usage.dailyCapUnavailable", { max: money(dailyMax) })
                    : t("usage.dailyCapValue", { spent: money(spent), max: money(dailyMax) })}
                </span>
              </span>
              <MeterTrack className="bg-muted h-2 overflow-hidden rounded-pill">
                <MeterIndicator className={cx("h-full", spent >= dailyMax ? "bg-failed" : "bg-primary")} />
              </MeterTrack>
            </Meter>
          </div>
        )}
        <UsageLimitsPanel />
      </aside>}
      </div>

      {summary.groups.length > 0 && (
        <UsageTable groups={summary.groups} totals={totals} group={prefs.group} metric={prefs.metric} period={prefs.period}
          countLabel={countLabel} showFailures={!sessionsOnly} linkTasks={prefs.source === "tasks"}
          focus={focus} onFocus={setFocus} label={label} />
      )}

      {all.length > 0 && (
        <div className={cx("grid items-start gap-6", global && "xl:grid-cols-[minmax(0,1fr)_auto]")}>
          <UsageCalendar days={calendar} format={metricText} dayLabel={dayLabel} />
          {global && <HourHeatmap days={prefs.period} source={prefs.source} />}
        </div>
      )}

      {/* Os relatórios abaixo e a limpeza do histórico abrangem todos os projetos. */}
      {global && <>
        {/* O Diário mede resumos e falas: não tem tarefas, sessões nem ferramentas para listar. */}
        {prefs.source !== "journal" && (
          <div className="grid items-start gap-6 xl:grid-cols-2">
            <CostliestTasks days={prefs.period} source={prefs.source} />
            <ToolUsagePanel days={prefs.period} source={prefs.source} />
          </div>
        )}

        {/* O planejamento só recebe gasto das tarefas; as sessões locais não têm item. */}
        {settings.workInUsage && prefs.source !== "journal" && prefs.source !== "sessions" && (
          <UsageWorkPanel source={prefs.source} days={prefs.period} />
        )}

        {/* Cobertura, entregas e exportar/limpar o histórico: detalhe e manutenção, no fim da página. */}
        {/* As tentativas são só das tarefas; as sessões locais não têm tentativa. */}
        {prefs.source !== "journal" && prefs.source !== "sessions" && <UsageAttemptsPanel source={prefs.source} days={prefs.period} />}
        {prefs.source !== "journal" && <UsageHistoryActions source={prefs.source} days={prefs.period} />}
      </>}
    </section>
  );
}

/** Diferença em pontos percentuais ("↑ 3 p.p."), com a abreviação do idioma ativo. */
function pointsText(diff: number, t: TFunction): string {
  const points = Math.round(diff * 100);
  const value = t("projectHealth.points", { value: count(Math.abs(points)) });
  return `${points === 0 ? "=" : points > 0 ? "↑" : "↓"} ${value}`;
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
  const costMode = useCostDisplay();
  const download = (kind: CsvKind) => {
    const today = new Date();
    const csv = kind === "detailed"
      ? detailedCsv(rows, projects, separator)
      : dailyCsv(rows, {
        projects, group, period, today, separator, label, costMode,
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

function Stat({ label, value, detail, change, days }: {
  label: string;
  value: string;
  detail?: string;
  /** Variação contra o período anterior, já como texto. */
  change?: string | null;
  days: number;
}) {
  const { t } = useTranslation();
  return (
    <div className="border-line flex min-w-0 flex-col rounded-lg border px-4 py-3">
      <dt className="text-muted-fg truncate text-xs">{label}</dt>
      <dd data-av-figure className="truncate text-lg font-semibold tabular-nums">{value}</dd>
      {detail && <dd className="text-muted-fg truncate text-xs tabular-nums">{detail}</dd>}
      {change && <dd className="text-muted-fg text-xs tabular-nums">{t("usage.vsPrevious", { change, count: days })}</dd>}
    </div>
  );
}

function Segmented({ label, value, options, onChange, scroll = false }: {
  label: string;
  value: string;
  options: [string, string][];
  onChange: (value: string) => void;
  /** Rola na horizontal quando não cabe; o respiro guarda o anel de foco, que o `overflow` cortaria. */
  scroll?: boolean;
}) {
  const control = (
    <SegmentedControl aria-label={label} value={value} onValueChange={(v) => v && onChange(v)}>
      <SegmentedControlIndicator />
      {options.map(([v, text]) => <SegmentedControlItem key={v} value={v}>{text}</SegmentedControlItem>)}
    </SegmentedControl>
  );
  return scroll ? <div className="min-w-0 overflow-x-auto p-0.5">{control}</div> : control;
}
