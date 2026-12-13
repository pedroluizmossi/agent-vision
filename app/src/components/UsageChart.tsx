import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { axisTicks, seriesStyle, type UsageDay, type UsageMetric, type UsageSummary } from "@/lib/usage";
import { formatMetric } from "@/lib/usage-format";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const legendHintAction = defineControl("usageChart.legendHint", "usage.legendHint");


/** Gráfico de barras empilhadas por dia, com eixo, média, teto diário, dica por dia e legenda que liga e desliga séries. */
export function UsageChart({ summary, metric, hidden, focus, onFocus, onToggle, label, dayLabel, cap, title, controls }: {
  summary: UsageSummary;
  metric: UsageMetric;
  /** Séries escondidas pela legenda. */
  hidden: ReadonlySet<number>;
  /** Série em destaque (mouse sobre a legenda ou a tabela). */
  focus: number | null;
  onFocus: (series: number | null) => void;
  onToggle: (series: number) => void;
  label: (key: string, text: string) => string;
  dayLabel: (day: string) => string;
  /** Teto de gasto diário, desenhado como linha quando cabe na escala. */
  cap: number | null;
  title: string;
  controls: ReactNode;
}) {
  const { t } = useTranslation();
  const [hover, setHover] = useState<number | null>(null);
  const visible = (day: UsageDay) => day.parts.reduce((sum, part, i) => (hidden.has(i + 1) ? sum : sum + part), 0);
  const totals = summary.days.map(visible);
  const max = Math.max(0, ...totals);
  const average = totals.reduce((a, b) => a + b, 0) / Math.max(1, totals.length);
  const text = (value: number) => formatMetric(value, metric, t);
  const ticks = new Set(axisTicks(summary.days.map((d) => d.day)));
  const showCap = metric === "cost" && cap != null && cap > 0 && cap <= max;
  // A legenda vem na ordem das séries: a série `n` é `legend[n - 1]`.
  const nameOf = (series: number) => {
    const entry = summary.legend[series - 1];
    return entry ? label(entry.key, entry.label) : "";
  };
  // Dia sem nada visível não ganha dica: o balão de um dia vazio só repetiria "0".
  const hovered = hover == null || totals[hover] === 0 ? null : summary.days[hover];
  const paint = (series: number) => seriesStyle(summary.legend[series - 1]?.color ?? "");
  const anyData = summary.days.some((d) => d.total > 0);

  return (
    <figure className="border-line flex min-w-0 flex-col gap-3 rounded-lg border p-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <figcaption className="text-sm font-semibold">{title}</figcaption>
        <div className="flex flex-wrap items-center gap-2">{controls}</div>
      </div>
      {!anyData ? (
        <p className="text-muted-fg py-8 text-center text-sm">{t("usage.empty")}</p>
      ) : (
        <>
          <div className="relative h-48 xl:h-auto xl:min-h-48 xl:flex-1">
            {/* Grade discreta: só o máximo leva valor; o do meio parecia um valor destacado. */}
            {max > 0 && [1, 0.5].map((f) => (
              <div key={f} aria-hidden className="border-line/60 pointer-events-none absolute inset-x-0 border-t border-dashed" style={{ bottom: `${f * 100}%` }}>
                {f === 1 && <span className="text-muted-fg bg-bg absolute -top-2 left-0 pr-1 text-[10px] tabular-nums">{text(max)}</span>}
              </div>
            ))}
            {max > 0 && average > 0 && (
              <div aria-hidden className="border-primary/60 pointer-events-none absolute inset-x-0 z-10 border-t border-dashed" style={{ bottom: `${(average / max) * 100}%` }}>
                <span className="text-primary bg-bg absolute -top-2 right-0 pl-1 text-[10px] tabular-nums">{t("usage.average", { value: text(average) })}</span>
              </div>
            )}
            {showCap && (
              <div aria-hidden className="border-failed/70 pointer-events-none absolute inset-x-0 z-10 border-t" style={{ bottom: `${(cap / max) * 100}%` }}>
                <span className="text-failed bg-bg absolute -top-2 right-24 pl-1 text-[10px] tabular-nums">{t("usage.capLine", { value: text(cap) })}</span>
              </div>
            )}
            <ol aria-label={t("usage.chart.days")} className="flex h-full items-end gap-px" onMouseLeave={() => setHover(null)}>
              {summary.days.map((day, i) => {
                const total = totals[i];
                return (
                  <li key={day.day} className="flex h-full min-w-0 flex-1 flex-col justify-end"
                    aria-label={`${dayLabel(day.day)}: ${text(total)}`}
                    onMouseEnter={() => setHover(i)}>
                    <div className={cx("flex flex-col-reverse overflow-hidden rounded-t-sm", hover === i && "ring-fg/40 ring-1")}
                      style={{ height: max > 0 ? `${(total / max) * 100}%` : 0 }}>
                      {day.parts.map((part, s) => part > 0 && !hidden.has(s + 1) && (
                        <span key={s}
                          className={cx("bg-series block transition-opacity", focus != null && focus !== s + 1 && "opacity-25")}
                          style={{ ...paint(s + 1), height: `${(part / total) * 100}%` }} />
                      ))}
                    </div>
                  </li>
                );
              })}
            </ol>
            {hovered && (
              /* Dentro da área das barras, no alto: acima dela, o balão cobria os controles do gráfico. */
              <div role="tooltip" className="bg-bg border-line pointer-events-none absolute top-2 z-20 min-w-40 rounded-md border px-3 py-2 text-xs shadow-md"
                style={{ left: `${((hover! + 0.5) / summary.days.length) * 100}%`, transform: `translateX(-${((hover! + 0.5) / summary.days.length) * 100}%)` }}>
                <p className="mb-1 flex justify-between gap-4 font-medium">
                  <span>{dayLabel(hovered.day)}</span>
                  <span className="tabular-nums">{text(totals[hover!])}</span>
                </p>
                <ul className="flex flex-col gap-0.5">
                  {hovered.parts.map((part, s) => part > 0 && !hidden.has(s + 1) && (
                    <li key={s} className="flex items-center justify-between gap-4">
                      <span className="flex min-w-0 items-center gap-1.5">
                        <span aria-hidden style={paint(s + 1)} className="bg-series size-2 shrink-0 rounded-pill" />
                        <span className="truncate">{nameOf(s + 1)}</span>
                      </span>
                      <span className="text-muted-fg tabular-nums">{text(part)}</span>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </div>
          <div aria-hidden className="text-muted-fg flex gap-px text-[10px]">
            {summary.days.map((day, i) => (
              <span key={day.day} className="relative h-3 min-w-0 flex-1">
                {ticks.has(i) && <span className="absolute left-0 whitespace-nowrap">{dayLabel(day.day)}</span>}
              </span>
            ))}
          </div>
          <ul aria-label={t("usage.legend")} className="flex flex-wrap gap-x-1 gap-y-1 text-xs" onMouseLeave={() => onFocus(null)}>
            {summary.legend.map((entry) => {
              const off = hidden.has(entry.series);
              return (
                <li key={entry.key}>
                  <button type="button" aria-pressed={!off} title={t("usage.legendHint")}
                    {...legendHintAction.button(() => onToggle(entry.series))}
                    onMouseEnter={() => onFocus(entry.series)} onFocus={() => onFocus(entry.series)} onBlur={() => onFocus(null)}
                    className={cx("hover:bg-muted flex items-center gap-1.5 rounded-md px-1.5 py-0.5", off && "text-muted-fg line-through")}>
                    <span aria-hidden style={paint(entry.series)} className={cx("bg-series size-2.5 rounded-pill", off && "opacity-30")} />
                    {label(entry.key, entry.label)}
                  </button>
                </li>
              );
            })}
          </ul>
        </>
      )}
    </figure>
  );
}
