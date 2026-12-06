import { useTranslation } from "react-i18next";
import type { TokenUsage } from "@/api";
import { cx } from "@/lib/cx";
import { compactCount, count } from "@/lib/format";

export function TokenBreakdown({ tokens, showCache = false }: { tokens: TokenUsage; showCache?: boolean }) {
  const { t } = useTranslation();
  const metrics = [
    { key: "input", value: tokens.input, color: "text-primary" },
    { key: "output", value: tokens.output, color: "text-muted-fg" },
  ];
  if (showCache && tokens.cached) metrics.push({ key: "cacheRead", value: tokens.cached, color: "text-fg" });
  if (showCache && tokens.cache_write) metrics.push({ key: "cacheWrite", value: tokens.cache_write, color: "text-fg" });
  return (
    <span className="flex items-baseline gap-1.5 overflow-x-auto text-xs tabular-nums">
      {metrics.map(({ key, value, color }) => {
        const label = t(`task.tokenShort.${key}`, { value: compactCount(value) });
        const exact = t(`task.tokenCount.${key}`, { value: count(value) });
        return (
          <span key={key} title={exact} className={cx("border-line shrink-0 whitespace-nowrap not-first:border-s not-first:ps-1.5", color)}>
            {label === exact ? label : <><span aria-hidden>{label}</span><span className="sr-only">{exact}</span></>}
          </span>
        );
      })}
    </span>
  );
}
