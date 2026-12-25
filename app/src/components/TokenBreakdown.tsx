import { useTranslation } from "react-i18next";
import type { TokenUsage } from "@/api";
import { cx } from "@/lib/cx";
import { compactCount, count } from "@/lib/format";

/** Percentual da entrada que veio do cache (0–100), ou `null` quando não há leitura de cache. */
export function cacheHitPercent(tokens: TokenUsage): number | null {
  const cached = tokens.cached ?? 0;
  if (!cached || tokens.input <= 0) return null;
  return Math.min(100, Math.round((cached / Math.max(tokens.input, cached)) * 100));
}

function tokenSegments(tokens: TokenUsage, showCache: boolean) {
  const cached = showCache ? (tokens.cached ?? 0) : 0;
  const cacheWrite = showCache ? (tokens.cache_write ?? 0) : 0;
  const effectiveInput = Math.max(tokens.input, cached + cacheWrite);
  const freshInput = Math.max(0, effectiveInput - cached - cacheWrite);
  const total = effectiveInput + tokens.output;
  if (total <= 0) return [];
  return [
    { key: "cacheRead", value: cached, bar: "bg-completed/80" },
    { key: "cacheWrite", value: cacheWrite, bar: "bg-waiting/80" },
    { key: "input", value: freshInput, bar: "bg-primary/80" },
    { key: "output", value: tokens.output, bar: "bg-running/80" },
  ]
    .filter((item) => item.value > 0)
    .map((item) => ({ ...item, pct: (item.value / total) * 100 }));
}

export function TokenBreakdown({ tokens, showCache = false, vertical = false }: { tokens: TokenUsage; showCache?: boolean; vertical?: boolean }) {
  const { t } = useTranslation();
  const metrics = [
    { key: "input", value: tokens.input, dot: "bg-primary/80" },
    { key: "output", value: tokens.output, dot: "bg-running/80" },
  ];
  if (showCache && tokens.cached) metrics.push({ key: "cacheRead", value: tokens.cached, dot: "bg-completed/80" });
  if (showCache && tokens.cache_write) metrics.push({ key: "cacheWrite", value: tokens.cache_write, dot: "bg-waiting/80" });
  if (vertical) {
    const segments = tokenSegments(tokens, showCache);
    return (
      <span className="flex flex-col gap-1.5 text-xs tabular-nums">
        {segments.length > 0 && (
          <span role="img" aria-label={t("task.tokenBarLabel")} className="bg-muted flex h-1.5 w-full gap-px overflow-hidden rounded-pill">
            {segments.map(({ key, bar, pct }) => (
              <span
                key={key}
                aria-hidden
                className={cx("h-full min-w-[2px] first:rounded-s-pill last:rounded-e-pill", bar)}
                style={{ width: `${pct}%` }}
              />
            ))}
          </span>
        )}
        <span className="flex flex-col gap-1">
          {metrics.map(({ key, value, dot }) => {
            const compact = compactCount(value);
            const exact = count(value);
            return (
              <span key={key} className="flex items-center justify-between gap-2" title={t("task.tokenCount." + key, { value: exact })}>
                <span className="text-muted-fg inline-flex items-center gap-1.5">
                  <span aria-hidden className={cx("size-1.5 shrink-0 rounded-pill", dot)} />
                  {t("details." + key)}
                </span>
                <span className="font-medium">
                  {compact === exact ? exact : <><span aria-hidden>{compact}</span><span className="sr-only">{exact}</span></>}
                </span>
              </span>
            );
          })}
        </span>
      </span>
    );
  }
  return (
    <span className="text-muted-fg flex flex-wrap items-center gap-x-2.5 gap-y-0.5 text-xs tabular-nums">
      {metrics.map(({ key, value, dot }) => {
        const label = t(`task.tokenShort.${key}`, { value: compactCount(value) });
        const exact = t(`task.tokenCount.${key}`, { value: count(value) });
        return (
          <span key={key} title={exact} className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap">
            <span aria-hidden className={cx("size-1.5 shrink-0 rounded-pill", dot)} />
            {label === exact ? label : <><span aria-hidden>{label}</span><span className="sr-only">{exact}</span></>}
          </span>
        );
      })}
    </span>
  );
}
