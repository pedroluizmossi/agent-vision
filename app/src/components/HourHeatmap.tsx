import { memo } from "react";
import { useTranslation } from "react-i18next";
import type { UsageSource } from "@/api";
import i18n from "@/lib/i18n";
import { useHourActivity } from "@/lib/daemon";
import { count } from "@/lib/format";
import { cx } from "@/lib/cx";

const LEVEL_CLASS = ["bg-muted", "bg-primary/25", "bg-primary/50", "bg-primary/75", "bg-primary"] as const;
const HOURS = Array.from({ length: 24 }, (_, h) => h);
/** Linhas de segunda (1) a domingo (0), como no calendário. */
const WEEKDAYS = [1, 2, 3, 4, 5, 6, 0];

function weekdayName(weekday: number): string {
  // 2024-01-07 foi um domingo.
  return new Intl.DateTimeFormat(i18n.resolvedLanguage, { weekday: "short", timeZone: "UTC" }).format(Date.UTC(2024, 0, 7 + weekday));
}

/** Mapa de calor dia da semana × hora local: quando os agents mais trabalham. */
export const HourHeatmap = memo(function HourHeatmap({ days, source }: { days: number; source: UsageSource }) {
  const { t } = useTranslation();
  const rows = useHourActivity(days, source).data ?? [];
  if (rows.length === 0) return null;
  const grid = new Map(rows.map((r) => [`${r.weekday}-${r.hour}`, r.count]));
  const max = Math.max(...rows.map((r) => r.count));
  const busiest = rows.reduce((best, r) => (r.count > best.count ? r : best), rows[0]);
  const unit = t(`usage.count.${source}`).toLocaleLowerCase(i18n.resolvedLanguage);
  return (
    <figure className="flex min-w-0 flex-col gap-2">
      <figcaption className="text-sm font-semibold">{t("usage.byHour.title")}</figcaption>
      <div className="overflow-x-auto pb-1">
        <div
          role="img"
          aria-label={t("usage.byHour.summary", { day: weekdayName(busiest.weekday), hour: busiest.hour, count: count(busiest.count), unit })}
          className="grid w-max gap-0.5 text-[10px]"
          style={{ gridTemplateColumns: `auto repeat(24, 0.75rem)` }}
        >
          <span />
          {HOURS.map((h) => (
            <span key={h} aria-hidden className="text-muted-fg text-center">{h % 6 === 0 ? h : ""}</span>
          ))}
          {WEEKDAYS.map((weekday) => (
            <div key={weekday} className="contents">
              <span aria-hidden className="text-muted-fg pr-1 leading-3">{weekdayName(weekday)}</span>
              {HOURS.map((hour) => {
                const value = grid.get(`${weekday}-${hour}`) ?? 0;
                const level = value === 0 ? 0 : Math.max(1, Math.ceil((value / max) * 4));
                return (
                  <span key={hour} data-level={level}
                    title={t("usage.byHour.cell", { day: weekdayName(weekday), hour, count: count(value), unit })}
                    className={cx("size-3 rounded-sm", LEVEL_CLASS[level])} />
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </figure>
  );
});
