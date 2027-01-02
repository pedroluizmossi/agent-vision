import { useScope } from "@/lib/workspaces";
import { projectOf } from "@/lib/projects";
import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import {
  Menu, MenuContent, MenuGroupLabel, MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger,
} from "@ui-sdk/react/menu";
import { Button } from "@ui-sdk/react/button";
import { ChartColumnIcon, DownloadIcon, ListIcon, RefreshCwIcon, TableIcon, AlertTriangleIcon } from "lucide-react";
import type { Project, UsageRow } from "@/api";
import { useProjects, useUsage } from "@/lib/daemon";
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
  saveCsv,
  type CsvSeparator,
} from "@/lib/usage-csv";
import { cx } from "@/lib/cx";
import { CostliestTasks } from "./CostliestTasks";
import { HourHeatmap } from "./HourHeatmap";
import { ToolUsagePanel } from "./ToolUsagePanel";
import { UsageCalendar } from "./UsageCalendar";
import { UsageChart } from "./UsageChart";
import { UsageAttemptsPanel } from "./UsageAttemptsPanel";
import { UsageContextPanel } from "./UsageContextPanel";
import { UsageHistoryActions } from "./UsageHistoryActions";
import { UsageOriginPanel } from "./UsageOriginPanel";
import { UsageWorkPanel } from "./UsageWorkPanel";
import { OriginSelect } from "./OriginSelect";
import { type Origin, readOrigin } from "@/lib/origin";
import { useUserSettings } from "@/lib/settings-context";
import { UsageLimitsPanel } from "./UsageLimits";
import { UsageTable } from "./UsageTable";
import i18n from "@/lib/i18n";

type UsagePrefs = {
  period: UsagePeriod;
  group: UsageGroup;
  metric: UsageMetric;
  source: UsageSource;
  /** Quem pediu; ausente, todos. */
  origin?: Origin;
  csvSeparator?: CsvSeparator;
};
const DEFAULT_PREFS: UsagePrefs = { period: 30, group: "project", metric: "cost", source: "tasks" };
const EMPTY: UsageRow[] = [];
const NO_PROJECTS: Project[] = [];

function validPrefs(value: Partial<UsagePrefs>): UsagePrefs {
  return {
    period: USAGE_PERIODS.includes(value.period as UsagePeriod) ? value.period! : DEFAULT_PREFS.period,
    group: USAGE_GROUPS.includes(value.group as UsageGroup) ? value.group! : DEFAULT_PREFS.group,
    metric: USAGE_METRICS.includes(value.metric as UsageMetric) ? value.metric! : DEFAULT_PREFS.metric,
    source: USAGE_SOURCES.includes(value.source as UsageSource) ? value.source! : DEFAULT_PREFS.source,
    origin: readOrigin(value.origin),
    csvSeparator: CSV_SEPARATORS.includes(value.csvSeparator as CsvSeparator) ? value.csvSeparator : undefined,
  };
}

export function UsageView() {
  const { t } = useTranslation();
  const [saved, setSaved] = usePersistentState<Partial<UsagePrefs>>("av.usage", DEFAULT_PREFS);
  const prefs = validPrefs(saved ?? {});
  const settings = useUserSettings();
  // Grupos escondidos pela legenda, pela chave: a posição no ranking muda quando chega uso novo.
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [focus, setFocus] = useState<number | null>(null);
  const set = (patch: Partial<UsagePrefs>) => {
    if ("origin" in patch || patch.group !== undefined || patch.source !== undefined || patch.period !== undefined || patch.metric !== undefined) {
      setHidden(new Set());
    }
    setSaved({ ...prefs, ...patch });
  };
  // Um ano de uma vez: o período, o anterior (para comparar) e o calendário saem da mesma consulta.
  const usage = useUsage(USAGE_FETCH_DAYS, prefs.source, prefs.origin);
  const scan = useScanSessions();
  // Nas sessões, a contagem é de sessões ativas no dia; com as duas origens, soma tudo.
  const countLabel = t(`usage.count.${prefs.source}`);
  // Sessões não têm falhas; só as tarefas abrem uma tela própria.
  const sessionsOnly = prefs.source === "sessions";
  const projects = useProjects().data ?? NO_PROJECTS;
  const scope = useScope();
  const global = !scope.param;
  // Sem dado ainda, zeros e "nada rodou" seriam mentira; ao trocar a origem, o que está na tela é da anterior.
  const loaded = usage.data !== undefined;
  const loading = usage.isPending || usage.isPlaceholderData;
  const { param: scoped, includes } = scope;
  const all = useMemo(
    () => (scoped ? (usage.data ?? EMPTY).filter((row) => includes(projectOf(row.cwd, projects)?.id)) : usage.data ?? EMPTY),
    [usage.data, scoped, includes, projects],
  );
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
  const metricText = useCallback((value: number) => formatMetric(value, prefs.metric, t), [prefs.metric, t]);
  const { totals } = summary;
  const unpriced = useMemo(() => unpricedModels(current), [current]);
  const language = i18n.resolvedLanguage;
  const dayLabel = useMemo(() => {
    const format = new Intl.DateTimeFormat(language, { day: "numeric", month: "short" });
    return (day: string) => format.format(new Date(`${day}T12:00:00`));
  }, [language]);
  const vs = (now: number, before: number) => changeText(change(now, before));
  const failureRate = (x: UsageTotals) => (x.tasks ? x.failed / x.tasks : 0);
  const tokens = (x: UsageTotals) => x.tokensIn + x.tokensOut;
  const toggle = (key: string) => setHidden((old) => {
    const next = new Set(old);
    if (!next.delete(key)) next.add(key);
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
          <OriginSelect value={prefs.origin} onChange={(origin) => set({ origin })} />
          {(prefs.source === "sessions" || prefs.source === "all") && (
            <Button onClick={() => scan.start.mutate(undefined)} disabled={scan.running}>
              <RefreshCwIcon aria-hidden className={cx(scan.running && "animate-spin")} /> {t("usage.scanSessions")}
            </Button>
          )}
          <Segmented label={t("usage.period")} value={String(prefs.period)}
            options={USAGE_PERIODS.map((p) => [String(p), t("usage.days", { count: p })])}
            onChange={(v) => set({ period: Number(v) as UsagePeriod })} />
          <CsvMenu rows={current} projects={projects} group={prefs.group} period={prefs.period} label={label}
            separator={prefs.csvSeparator ?? defaultCsvSeparator(i18n.resolvedLanguage)} countLabel={countLabel}
            onSeparatorChange={(csvSeparator) => set({ csvSeparator })} />
        </div>
      </header>

      {usage.isError && <p role="alert" className="text-failed text-sm">{t("usage.error")}</p>}
      {loading && <p role="status" className="text-muted-fg text-sm">{t("usage.loading")}</p>}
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

      {loaded && <dl aria-label={t("usage.totals")} aria-busy={loading} className="grid grid-cols-[repeat(auto-fit,minmax(11rem,1fr))] gap-3">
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
      </dl>}

      {/* Em telas largas o gráfico estica até a altura da coluna ao lado (limites de várias contas). */}
      <div className={cx("grid gap-6", global && "xl:grid-cols-[minmax(0,1fr)_22rem]")}>
      {loaded && <UsageChart summary={summary} metric={prefs.metric} hidden={hidden} focus={focus} onFocus={setFocus} onToggle={toggle}
        label={label} dayLabel={dayLabel}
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
            {/* Com "Tarefas e sessões" as métricas passam da largura do cartão: rola em vez de vazar. */}
            <span className="flex min-w-0 max-w-full items-center gap-1.5">
              <span aria-hidden className="text-muted-fg shrink-0 text-xs">{t("usage.metric")}</span>
              <Segmented scroll label={t("usage.metric")} value={prefs.metric}
                options={USAGE_METRICS.map((m) => [m, m === "tasks" ? countLabel : t(`usage.metric.${m}`)])}
                onChange={(v) => set({ metric: v as UsageMetric })} />
            </span>
          </>
        )} />}

      {/* Ao lado do gráfico em telas largas; embaixo dele nas estreitas. */}
      {global && <aside aria-label={t("usage.planLimits")} className="flex min-w-0 flex-col gap-4">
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
          {global && !prefs.origin && <HourHeatmap days={prefs.period} source={prefs.source} />}
        </div>
      )}

      {/* O contexto é medido por turno de tarefa: as sessões locais não têm. Ele, as horas, as ferramentas e as tarefas mais caras
          não separam quem pediu: com o filtro, sairiam números de outro recorte. */}
      {prefs.origin && <p className="text-muted-fg text-xs">{t("usage.origin.hidden")}</p>}
      {prefs.source !== "sessions" && <UsageContextPanel days={prefs.period} project={scope.param} origin={prefs.origin} />}

      {/* Os relatórios abaixo e a limpeza do histórico abrangem todos os projetos. */}
      {global && <>
          <UsageOriginPanel source={prefs.source} days={prefs.period} origin={prefs.origin} onPick={(origin) => set({ origin })} />

          {!prefs.origin && <div className="grid items-start gap-6 xl:grid-cols-2">
            <CostliestTasks days={prefs.period} source={prefs.source} />
            <ToolUsagePanel days={prefs.period} source={prefs.source} />
          </div>}

        {/* O planejamento só recebe gasto das tarefas; as sessões locais não têm item. */}
        {settings.workInUsage && prefs.source !== "sessions" && (
          <UsageWorkPanel source={prefs.source} days={prefs.period} origin={prefs.origin} />
        )}

        {/* Cobertura, entregas e exportar/limpar o histórico: detalhe e manutenção, no fim da página. */}
        {/* As tentativas são só das tarefas; as sessões locais não têm tentativa. */}
        {prefs.source !== "sessions" && <UsageAttemptsPanel source={prefs.source} days={prefs.period} origin={prefs.origin} />}
        {<UsageHistoryActions source={prefs.source} days={prefs.period} origin={prefs.origin} />}
      </>}
    </section>
  );
}

/** Diferença em pontos percentuais ("↑ 3 p.p."), com a abreviação do idioma ativo. */
function pointsText(diff: number, t: TFunction): string {
  const points = Math.round(diff * 100);
  const value = t("usage.points", { value: count(Math.abs(points)) });
  return `${points === 0 ? "=" : points > 0 ? "↑" : "↓"} ${value}`;
}

type CsvKind = "daily" | "detailed";

function CsvMenu({ rows, projects, group, period, countLabel, separator, label, onSeparatorChange }: {
  rows: UsageRow[];
  projects: Project[];
  group: UsageGroup;
  period: UsagePeriod;
  /** O que as linhas contam: tarefas, sessões ou as duas. */
  countLabel: string;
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
          day: t("usage.csv.day"), group: t(`usage.group.${group}`), tasks: countLabel,
          failed: t("usage.failed"), cost: t("usage.csv.cost"), hours: t("usage.csv.hours"),
        },
      });
    saveCsv(csv, csvFileName(today));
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
