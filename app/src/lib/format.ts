import type { Task } from "@/api";
import i18n from "@/lib/i18n";

type LocaleFormatters = {
  locale: string;
  hours: Intl.NumberFormat;
  minutes: Intl.NumberFormat;
  seconds: Intl.NumberFormat;
  fractionalSeconds: Intl.NumberFormat;
  milliseconds: Intl.NumberFormat;
  time: Intl.DateTimeFormat;
  date: Intl.DateTimeFormat;
  dateTime: Intl.DateTimeFormat;
  relative: Intl.RelativeTimeFormat;
  usd: Intl.NumberFormat;
  fractionalUsd: Intl.NumberFormat;
};

function createFormatters(locale: string): LocaleFormatters {
  const unit = (unit: string) => new Intl.NumberFormat(locale, {
    style: "unit", unit, unitDisplay: "narrow",
  });
  const usd = (digits: number) => new Intl.NumberFormat(locale, {
    style: "currency", currency: "USD", minimumFractionDigits: digits, maximumFractionDigits: digits,
  });
  return {
    locale,
    hours: unit("hour"),
    minutes: unit("minute"),
    seconds: unit("second"),
    fractionalSeconds: new Intl.NumberFormat(locale, {
      style: "unit", unit: "second", unitDisplay: "narrow", maximumFractionDigits: 1,
    }),
    milliseconds: unit("millisecond"),
    time: new Intl.DateTimeFormat(locale, { timeStyle: "medium" }),
    date: new Intl.DateTimeFormat(locale),
    dateTime: new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "medium" }),
    relative: new Intl.RelativeTimeFormat(locale, { numeric: "auto", style: "short" }),
    usd: usd(2),
    fractionalUsd: usd(4),
  };
}

let formatters: LocaleFormatters | undefined;

function getFormatters() {
  const locale = i18n.resolvedLanguage ?? "en";
  if (formatters?.locale !== locale) formatters = createFormatters(locale);
  return formatters;
}

export function duration(task: Task, now: number): string {
  if (!task.started_at) return "—";
  const start = Date.parse(task.started_at);
  const end = task.finished_at ? Date.parse(task.finished_at) : now;
  const s = Math.max(0, Math.floor((end - start) / 1000));
  if (!Number.isFinite(s)) return "—";
  const { hours, minutes, seconds } = getFormatters();
  if (s < 60) return seconds.format(s);
  if (s < 3600) return `${minutes.format(Math.floor(s / 60))} ${seconds.format(s % 60)}`;
  return `${hours.format(Math.floor(s / 3600))} ${minutes.format(Math.floor((s % 3600) / 60))}`;
}

/** Intervalo em milissegundos, com décimos de segundo abaixo de 10 s (passos da linha do tempo). */
export function elapsed(ms: number): string {
  const { hours, minutes, seconds, fractionalSeconds, milliseconds } = getFormatters();
  const value = Math.max(0, ms);
  if (value < 1000) return milliseconds.format(Math.round(value));
  if (value < 10_000) return fractionalSeconds.format(Math.floor(value / 100) / 10);
  const s = Math.floor(value / 1000);
  if (s < 60) return seconds.format(s);
  if (s < 3600) return `${minutes.format(Math.floor(s / 60))} ${seconds.format(s % 60)}`;
  return `${hours.format(Math.floor(s / 3600))} ${minutes.format(Math.floor((s % 3600) / 60))}`;
}

export function timeOfDay(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? getFormatters().time.format(timestamp) : "—";
}

export function dateTime(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? getFormatters().dateTime.format(timestamp) : "—";
}

export function relative(iso: string, now: number): string {
  const timestamp = Date.parse(iso);
  if (!Number.isFinite(timestamp)) return "—";
  const s = Math.floor((now - timestamp) / 1000);
  const { relative, date } = getFormatters();
  if (s < 60) return relative.format(0, "second");
  if (s < 3600) return relative.format(-Math.floor(s / 60), "minute");
  if (s < 86400) return relative.format(-Math.floor(s / 3600), "hour");
  return date.format(timestamp);
}

export function basename(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? path;
}

export const count = (n: number) => n.toLocaleString(i18n.resolvedLanguage);

export const shortId = (id: string) => id.slice(0, 8);

export function cost(usd: number | null): string | null {
  if (usd == null) return null;
  const format = getFormatters();
  return (usd < 1 ? format.fractionalUsd : format.usd).format(usd);
}

/** Total em dólar com dois decimais, para somas (o `cost` detalha valores abaixo de US$ 1). */
export const money = (usd: number) => getFormatters().usd.format(usd);

export function toolSummary(input: unknown): string {
  if (input == null) return "";
  if (typeof input === "object" && !Array.isArray(input)) {
    const obj = input as Record<string, unknown>;
    for (const key of ["command", "file_path", "path", "pattern", "url", "query", "description"]) {
      if (typeof obj[key] === "string") return obj[key] as string;
    }
  }
  return JSON.stringify(input);
}

/** Tamanho em bytes com a unidade adequada (kB, MB, GB), no idioma ativo. */
export function bytes(n: number): string {
  const units = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
  let value = n;
  let i = 0;
  while (value >= 1000 && i < units.length - 1) {
    value /= 1000;
    i++;
  }
  return new Intl.NumberFormat(i18n.resolvedLanguage, {
    style: "unit",
    unit: units[i],
    unitDisplay: "short",
    maximumFractionDigits: value < 10 && i > 0 ? 1 : 0,
  }).format(value);
}
