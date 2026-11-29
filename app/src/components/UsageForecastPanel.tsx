import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { AlertTriangleIcon, InfoIcon } from "lucide-react";
import type { UsageForecast } from "@/api";
import { runCommand } from "@/lib/commands";
import { useUsageForecast } from "@/lib/daemon";
import { money } from "@/lib/format";
import i18n from "@/lib/i18n";
import { useUserSettings } from "@/lib/settings-context";
import type { UsageSource } from "@/lib/usage";
import { compact } from "@/lib/usage-format";
import {
  CHART_MIN_DAYS, budgetCrossDay, budgetStatus, forecastBar, forecastChart, forecastMetric, variability, type BudgetStatus,
} from "@/lib/usage-forecast";
import { cx } from "@/lib/cx";

const STATUS_CLASS: Record<BudgetStatus, string> = { ok: "text-completed", risk: "text-cancelled", over: "text-failed" };

/**
 * Projeção do gasto até o fim do período (`GET /api/stats/usage/forecast`), compacta, na coluna de orçamento
 * e limites: mediana, faixa, barra com o realizado e o orçamento, e os detalhes do método num popover.
 * Período e orçamento vêm de Configurações → Geral; a métrica, do custo mostrado.
 */
export function UsageForecastPanel({ source, dayLabel }: { source: UsageSource; dayLabel: (day: string) => string }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const budget = settings.forecastBudgetUsd;
  const query = useUsageForecast(source === "journal" ? null : {
    source, metric: forecastMetric(settings.costDisplay), period: settings.forecastPeriod, budget,
  });
  const forecast = query.data;
  if (source === "journal") return null;
  const month = forecast
    ? new Intl.DateTimeFormat(i18n.resolvedLanguage, { month: "long", timeZone: "UTC" }).format(new Date(`${forecast.period_start}T12:00:00Z`))
    : "";
  const title = t(`usage.forecast.title.${settings.forecastPeriod}`, { month });
  return (
    <section aria-label={title} className="flex min-w-0 flex-col">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold first-letter:uppercase">{title}</h2>
        {forecast?.total && <Details forecast={forecast} source={source} />}
      </div>
      <div className="border-line mt-2 flex flex-col gap-2 rounded-lg border px-3 py-2 text-sm">
        {query.isError && <p role="alert" className="text-failed">{t("usage.forecast.error")}</p>}
        {query.isPending && <p className="text-muted-fg">{t("usage.forecast.loading")}</p>}
        {forecast && (forecast.total
          ? <Projection forecast={forecast} budget={budget} dayLabel={dayLabel} />
          : <p className="text-muted-fg">{t("usage.forecast.insufficient", { days: forecast.history_days })}</p>)}
      </div>
    </section>
  );
}

function Projection({ forecast, budget, dayLabel }: { forecast: UsageForecast; budget: number | null; dayLabel: (day: string) => string }) {
  const { t } = useTranslation();
  const total = forecast.total!;
  const approx = forecast.metric === "equivalent" ? "~" : "";
  const value = (usd: number) => `${approx}${money(usd)}`;
  const today = forecast.history.find((h) => h.day === forecast.today)?.value ?? 0;
  const lastDay = forecast.daily.at(-1)?.day ?? forecast.today;
  const status = budgetStatus(forecast, budget);
  const cross = budgetCrossDay(forecast, budget);
  const bar = forecastBar(forecast, budget);
  const spread = variability(forecast);
  return (
    <>
      <div className="flex flex-wrap items-baseline justify-between gap-x-2">
        <span className="text-lg font-semibold tabular-nums">{value(total.p50)}</span>
        <span className="text-muted-fg text-xs">{t("usage.forecast.median", { day: dayLabel(lastDay) })}</span>
      </div>
      <p className="text-muted-fg -mt-1 text-xs tabular-nums">
        {t("usage.forecast.range", { from: value(total.p10), to: value(total.p90) })}
      </p>
      {bar && (
        <div role="img" className="bg-muted relative h-2 rounded-pill"
          aria-label={t("usage.forecast.bar", { realized: value(forecast.realized), median: value(total.p50), from: value(total.p10), to: value(total.p90) })}>
          <span className="bg-fg/60 absolute inset-y-0 left-0 rounded-pill" style={{ width: `${bar.realized}%` }} />
          <span className="bg-running/30 absolute inset-y-0" style={{ left: `${bar.p10}%`, width: `${Math.max(0.5, bar.p90 - bar.p10)}%` }} />
          <span className="bg-running absolute -inset-y-0.5 w-0.5" style={{ left: `${bar.p50}%` }} />
          {bar.budget != null && <span className="bg-failed absolute -inset-y-1 w-0.5" style={{ left: `${bar.budget}%` }} />}
        </div>
      )}
      <p className="text-muted-fg text-xs tabular-nums">
        {t("usage.forecast.realized", { cost: value(forecast.realized), today: value(today) })}
      </p>
      {budget != null && status ? (
        <p className="text-xs">
          <span className={cx("font-medium", STATUS_CLASS[status])}>{t(`usage.forecast.budget.${status}`, { budget: money(budget) })}</span>
          {(cross || forecast.over_budget != null) && (
            <span className="text-muted-fg">
              {" · "}{cross ? t("usage.forecast.crosses", { day: dayLabel(cross) })
                : t("usage.forecast.budgetChance", { percent: Math.round((forecast.over_budget ?? 0) * 100) })}
            </span>
          )}
        </p>
      ) : (
        <Button className="h-auto w-fit px-2 py-0.5 text-xs" onClick={() => runCommand("settings", { field: "forecastBudget" })}>
          {t("usage.forecast.setBudget")}
        </Button>
      )}
      {forecast.daily.length >= CHART_MIN_DAYS && <Chart forecast={forecast} budget={budget} dayLabel={dayLabel} />}
      {spread?.level === "volatile" && <p className="text-muted-fg text-xs">{t("usage.forecast.volatile")}</p>}
      {forecast.unpriced_tokens > 0 && (
        <p className="text-muted-fg flex items-start gap-1.5 text-xs">
          <AlertTriangleIcon aria-hidden className="mt-px size-3.5 shrink-0" />
          {t("usage.forecast.unpriced", { tokens: compact(forecast.unpriced_tokens) })}
        </p>
      )}
    </>
  );
}

/** Como a projeção saiu: método, histórico, quanto os dias variam e o que fica de fora. */
function Details({ forecast, source }: { forecast: UsageForecast; source: UsageSource }) {
  const { t } = useTranslation();
  const spread = variability(forecast);
  const error = forecast.method === "holt_winters" ? forecast.model_mae : forecast.baseline_mae;
  return (
    <Popover>
      <PopoverTrigger render={<Button />} aria-label={t("usage.forecast.details")} title={t("usage.forecast.details")}
        className="text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none">
        <InfoIcon aria-hidden className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent className="w-72">
        <PopoverTitle className="text-sm font-medium">{t("usage.forecast.details")}</PopoverTitle>
        <ul className="text-muted-fg mt-2 flex flex-col gap-1 text-xs">
          <li>{t("usage.forecast.help")}</li>
          <li>{t(`usage.forecast.method.${forecast.method}`)} · {t("usage.forecast.history", { count: forecast.history_days })}</li>
          {error != null && spread && (
            <li className="tabular-nums">
              {t("usage.forecast.errorShare", { error: money(error), share: Math.round(spread.share * 100) })}
              {" · "}{t(`usage.forecast.variability.${spread.level}`)}
            </li>
          )}
          {source === "all" && <li>{t("usage.forecast.noJournal")}</li>}
        </ul>
      </PopoverContent>
    </Popover>
  );
}

const W = 300, H = 60;

/** Acumulado do período, baixo e com altura fixa: só o desenho estica; as datas ficam no HTML. */
function Chart({ forecast, budget, dayLabel }: { forecast: UsageForecast; budget: number | null; dayLabel: (day: string) => string }) {
  const { t } = useTranslation();
  const chart = forecastChart(forecast, budget);
  const span = Math.max(1, chart.days.length);
  const x = (i: number) => (i / span) * W;
  const y = (v: number) => H - (v / chart.max) * H;
  const points = (line: [number, number][]) => line.map(([i, v]) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(" ");
  const band = `${points(chart.p90)} ${points([...chart.p10].reverse())}`;
  return (
    <figure className="flex flex-col gap-0.5">
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={t("usage.forecast.chart")} className="h-16 w-full overflow-visible">
        <line x1={0} x2={W} y1={H} y2={H} className="stroke-line" vectorEffect="non-scaling-stroke" />
        {budget != null && (
          <line x1={0} x2={W} y1={y(budget)} y2={y(budget)} className="stroke-failed" strokeDasharray="4 3" vectorEffect="non-scaling-stroke" />
        )}
        <polygon points={band} className="fill-running/15" />
        <polyline points={points(chart.p50)} fill="none" className="stroke-running" strokeWidth={1.5} strokeDasharray="4 3" vectorEffect="non-scaling-stroke" />
        {chart.realized.length > 1 && (
          <polyline points={points(chart.realized)} fill="none" className="stroke-fg" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
        )}
      </svg>
      <figcaption aria-hidden className="text-muted-fg flex justify-between text-[10px]">
        <span>{dayLabel(chart.days[0])}</span>
        <span>{dayLabel(chart.days.at(-1)!)}</span>
      </figcaption>
    </figure>
  );
}
