import { memo } from "react";
import { useTranslation } from "react-i18next";
import i18n from "@/lib/i18n";
import { calendarWeeks } from "@/lib/usage-calendar";
import { cx } from "@/lib/cx";

const LEVEL_CLASS = ["bg-muted", "bg-primary/25", "bg-primary/50", "bg-primary/75", "bg-primary"] as const;

/** Nome curto do dia da semana (segunda = 0) no idioma ativo. */
function weekdayName(index: number): string {
  // 2024-01-01 foi uma segunda.
  return new Intl.DateTimeFormat(i18n.resolvedLanguage, { weekday: "short", timeZone: "UTC" }).format(Date.UTC(2024, 0, 1 + index));
}

/** Calendário do último ano: uma coluna por semana, uma linha por dia, com meses, dias da semana e escala. */
export const UsageCalendar = memo(function UsageCalendar({ days, format, dayLabel }: {
  days: { day: string; total: number }[];
  format: (value: number) => string;
  dayLabel: (day: string) => string;
}) {
  const { t } = useTranslation();
  const weeks = calendarWeeks(days);
  const busiest = days.reduce((best, d) => (d.total > best.total ? d : best), days[0]);
  const monthFormat = new Intl.DateTimeFormat(i18n.resolvedLanguage, { month: "short", timeZone: "UTC" });
  // O mês aparece na semana em que ele começa (ou na primeira semana).
  const months = weeks.map((week, w) => {
    const first = week.find((cell) => cell && (w === 0 || cell.day.endsWith("-01")));
    return first ? monthFormat.format(new Date(`${first.day}T00:00:00Z`)) : null;
  });
  return (
    <figure className="flex min-w-0 flex-col gap-2">
      <figcaption className="text-sm font-semibold">{t("usage.calendar")}</figcaption>
      <div className="flex gap-1 overflow-x-auto pb-1">
        <div aria-hidden className="text-muted-fg flex flex-col gap-1 pt-4 pr-1 text-[10px]">
          {Array.from({ length: 7 }, (_, d) => (
            <span key={d} className="h-3 leading-3">{d % 2 === 0 ? weekdayName(d) : ""}</span>
          ))}
        </div>
        <div
          role="img"
          aria-label={t("usage.calendarSummary", { day: dayLabel(busiest.day), value: format(busiest.total) })}
          className="flex gap-1"
        >
          {weeks.map((week, w) => (
            <div key={week.find(Boolean)?.day ?? w} className="flex flex-col gap-1">
              <span aria-hidden className="text-muted-fg relative h-3 text-[10px]">
                {months[w] && <span className="absolute left-0 whitespace-nowrap">{months[w]}</span>}
              </span>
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
      </div>
      <p aria-hidden className="text-muted-fg flex items-center justify-end gap-1 text-[10px]">
        {t("usage.less")}
        {LEVEL_CLASS.map((level) => <span key={level} className={cx("size-2.5 rounded-sm", level)} />)}
        {t("usage.more")}
      </p>
    </figure>
  );
});
