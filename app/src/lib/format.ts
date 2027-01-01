import type { Task } from "@/api";
import i18n from "@/lib/i18n";
// O Codex no Windows manda `C:\\repo\\src\\a.rs`: o nome sai pela regra de caminhos (`lib/paths.ts`).
import { basename } from "@/lib/paths";
import { inputFiles } from "@/lib/work-summary";

type LocaleFormatters = {
  locale: string;
  compact: Intl.NumberFormat;
  hours: Intl.NumberFormat;
  minutes: Intl.NumberFormat;
  seconds: Intl.NumberFormat;
  fractionalSeconds: Intl.NumberFormat;
  milliseconds: Intl.NumberFormat;
  time: Intl.DateTimeFormat;
  shortTime: Intl.DateTimeFormat;
  dayMonth: Intl.DateTimeFormat;
  date: Intl.DateTimeFormat;
  dateTime: Intl.DateTimeFormat;
  relative: Intl.RelativeTimeFormat;
  usd: Intl.NumberFormat;
  centFractionUsd: Intl.NumberFormat;
};

function createFormatters(locale: string): LocaleFormatters {
  const unit = (unit: string) => new Intl.NumberFormat(locale, {
    style: "unit", unit, unitDisplay: "narrow",
  });
  return {
    locale,
    compact: new Intl.NumberFormat(locale, { notation: "compact", maximumSignificantDigits: 3 }),
    hours: unit("hour"),
    minutes: unit("minute"),
    seconds: unit("second"),
    fractionalSeconds: new Intl.NumberFormat(locale, {
      style: "unit", unit: "second", unitDisplay: "narrow", maximumFractionDigits: 1,
    }),
    milliseconds: unit("millisecond"),
    time: new Intl.DateTimeFormat(locale, { timeStyle: "medium" }),
    shortTime: new Intl.DateTimeFormat(locale, { timeStyle: "short" }),
    dayMonth: new Intl.DateTimeFormat(locale, { day: "numeric", month: "numeric" }),
    date: new Intl.DateTimeFormat(locale),
    dateTime: new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "medium" }),
    relative: new Intl.RelativeTimeFormat(locale, { numeric: "auto", style: "short" }),
    usd: new Intl.NumberFormat(locale, {
      style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: 2,
    }),
    centFractionUsd: new Intl.NumberFormat(locale, {
      style: "currency", currency: "USD", maximumSignificantDigits: 1,
    }),
  };
}

let formatters: LocaleFormatters | undefined;

function getFormatters() {
  const locale = i18n.resolvedLanguage ?? "en";
  if (formatters?.locale !== locale) formatters = createFormatters(locale);
  return formatters;
}

export function duration(task: Pick<Task, "started_at" | "finished_at">, now: number): string {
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
  // Arredonda antes de escolher a unidade: 999,6 ms é 1 s, não "1.000 ms".
  const value = Math.max(0, Math.round(ms));
  if (value < 1000) return milliseconds.format(value);
  if (value < 10_000) return fractionalSeconds.format(Math.floor(value / 100) / 10);
  const s = Math.floor(value / 1000);
  if (s < 60) return seconds.format(s);
  if (s < 3600) return `${minutes.format(Math.floor(s / 60))} ${seconds.format(s % 60)}`;
  return `${hours.format(Math.floor(s / 3600))} ${minutes.format(Math.floor((s % 3600) / 60))}`;
}

/**
 * Duração em segundos como texto curto, sem zeros à toa ("45 s", "5 min", "2 h 30 min", "3 dias"), no
 * idioma ativo. Para um prazo ou uma validade; a frequência ("a cada 5 s") monta a frase em volta.
 */
export function span(secs: number): string {
  const s = Math.max(0, Math.round(Number.isFinite(secs) ? secs : 0));
  const unit = (name: string, value: number) =>
    new Intl.NumberFormat(i18n.resolvedLanguage, { style: "unit", unit: name, unitDisplay: "short" }).format(value);
  const parts: string[] = [];
  const days = Math.floor(s / 86_400);
  const hours = Math.floor((s % 86_400) / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  const seconds = s % 60;
  if (days) parts.push(unit("day", days));
  if (hours) parts.push(unit("hour", hours));
  // Acima de um dia, minutos e segundos só poluem; abaixo, entram os que não são zero.
  if (!days && minutes) parts.push(unit("minute", minutes));
  if (!days && !hours && seconds) parts.push(unit("second", seconds));
  return parts.length ? parts.join(" ") : unit("second", 0);
}

export function timeOfDay(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? getFormatters().time.format(timestamp) : "—";
}

/** Hora sem segundos ("17:50"). */
export function shortTime(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? getFormatters().shortTime.format(timestamp) : "—";
}

/** Dia e mês, sem ano ("1/12"). */
export function dayMonth(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? getFormatters().dayMonth.format(timestamp) : "—";
}

/** Nome do mês de um dia `AAAA-MM-DD` ("novembro"). */
export function monthName(day: string): string {
  const timestamp = Date.parse(`${day}T12:00:00Z`);
  return Number.isFinite(timestamp)
    ? new Intl.DateTimeFormat(i18n.resolvedLanguage, { month: "long", timeZone: "UTC" }).format(timestamp)
    : "—";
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

/** Quanto falta até um instante ("em 5 min", "em 3 h", "amanhã"); um instante passado sai como `relative`. */
export function fromNow(iso: string, now: number): string {
  const timestamp = Date.parse(iso);
  if (!Number.isFinite(timestamp)) return "—";
  const s = Math.floor((timestamp - now) / 1000);
  if (s < 0) return relative(iso, now);
  const { relative: format, date } = getFormatters();
  const minutes = Math.max(1, Math.ceil(s / 60));
  if (minutes < 60) return format.format(minutes, "minute");
  if (s < 86400) return format.format(Math.max(1, Math.floor(s / 3600)), "hour");
  // Em dias de calendário: daqui a 44 h pode ser "depois de amanhã".
  const midnight = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((midnight(timestamp) - midnight(now)) / 86_400_000);
  if (days < 7) return format.format(days, "day");
  return date.format(timestamp);
}

/** Dia da semana, dia e mês, curtos ("qua., 9 de dez."), para cabeçalhos de dia. */
export function weekdayDay(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp)
    ? new Intl.DateTimeFormat(i18n.resolvedLanguage, { weekday: "short", day: "numeric", month: "short" }).format(timestamp)
    : "—";
}

/** O dia, com o mês por extenso curto e o ano ("25 de dez. de 2026"). */
export function dateMedium(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? new Intl.DateTimeFormat(i18n.resolvedLanguage, { dateStyle: "medium" }).format(timestamp) : "—";
}

/** Data e hora sem segundos, com o mês por extenso curto ("12 de dez. de 2026 09:00"). */
export function dateTimeShort(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp)
    ? new Intl.DateTimeFormat(i18n.resolvedLanguage, { dateStyle: "medium", timeStyle: "short" }).format(timestamp)
    : "—";
}

/**
 * O instante local de um prazo. O que tem só o dia chega como meia-noite UTC (`2026-12-31T00:00:00Z`), que no Brasil
 * ainda é a véspera: vale o dia escrito.
 */
export function dueInstant(iso: string): string {
  const day = /^(\d{4})-(\d{2})-(\d{2})(?:T00:00:00(?:\.0+)?Z)?$/.exec(iso);
  return day ? new Date(Number(day[1]), Number(day[2]) - 1, Number(day[3])).toISOString() : iso;
}

/** O dia local de um instante ("30/09/2026"); data inválida fica vazia. */
export function localDay(iso: string): string {
  const timestamp = Date.parse(iso);
  return Number.isFinite(timestamp) ? getFormatters().date.format(timestamp) : "";
}

/** Há quanto tempo, curto ("3 h", "12 d", "2 meses"); data inválida fica vazia. */
export function age(iso: string, now: number): string {
  const s = Math.max(0, Math.floor((now - Date.parse(iso)) / 1000));
  if (!Number.isFinite(s)) return "";
  const [value, unit] = s < 3600 ? [Math.max(1, Math.floor(s / 60)), "minute"] as const
    : s < 86400 ? [Math.floor(s / 3600), "hour"] as const
    : s < 60 * 86400 ? [Math.floor(s / 86400), "day"] as const
    : [Math.floor(s / (30 * 86400)), "month"] as const;
  return new Intl.NumberFormat(i18n.resolvedLanguage, { style: "unit", unit, unitDisplay: unit === "month" ? "short" : "narrow" }).format(value);
}

/** O último nome de um caminho do sistema, também do Windows (`lib/paths.ts`). */
export { basename } from "@/lib/paths";

export const count = (n: number) => n.toLocaleString(i18n.resolvedLanguage);

/** Contagem compacta a partir de mil, com até três algarismos significativos. */
export const compactCount = (n: number) => n < 1000 ? count(n) : getFormatters().compact.format(n);

/** Índice de benchmark, sempre com uma casa ("59,1"). */
export const score = (n: number) =>
  n.toLocaleString(i18n.resolvedLanguage, { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** Preço em dólar por milhão de tokens, sem zeros à direita ("$4", "$0.35"). */
export function perMillion(usd: number): string {
  // Abaixo de US$ 0,001 três casas dariam "US$ 0", e o modelo pareceria gratuito.
  if (usd > 0 && usd < 0.001) {
    return new Intl.NumberFormat(i18n.resolvedLanguage, {
      style: "currency", currency: "USD", maximumSignificantDigits: 1,
    }).format(usd);
  }
  return new Intl.NumberFormat(i18n.resolvedLanguage, {
    style: "currency", currency: "USD", minimumFractionDigits: 0,
    maximumFractionDigits: usd >= 10 ? 1 : usd >= 1 ? 2 : 3,
  }).format(usd);
}

/** Um dia `AAAA-MM-DD` no formato de data do idioma, sem depender do fuso. */
export function day(isoDay: string): string {
  const timestamp = Date.parse(`${isoDay}T12:00:00Z`);
  return Number.isFinite(timestamp)
    ? new Intl.DateTimeFormat(i18n.resolvedLanguage, { dateStyle: "medium", timeZone: "UTC" }).format(timestamp)
    : "—";
}

export const shortId = (id: string) => id.slice(0, 8);

/**
 * Valor em dólar: dois decimais, e só abaixo de um centavo mais casas (um algarismo
 * significativo), para um custo pequeno não aparecer como zero.
 */
export function money(usd: number): string {
  const format = getFormatters();
  const small = usd !== 0 && Math.abs(usd) < 0.005;
  return (small ? format.centFractionUsd : format.usd).format(usd);
}

/** O mesmo que `money`, para campos que podem não ter custo. */
export function cost(usd: number | null): string | null {
  return usd == null ? null : money(usd);
}

export function toolSummary(input: unknown): string {
  if (input == null) return "";
  // Lista de mudanças em arquivos (`file_change` do Codex): os nomes, com + para criado e − para apagado.
  if (Array.isArray(input) && input.length > 0 && input.every((c) => typeof (c as { path?: unknown })?.path === "string")) {
    return (input as { path: string; kind?: string }[])
      .map(({ path, kind }) => `${kind === "add" ? "+" : kind === "delete" ? "−" : ""}${basename(path)}`)
      .join(", ");
  }
  if (typeof input === "object" && !Array.isArray(input)) {
    const obj = input as Record<string, unknown>;
    // `cmd` é do `exec_command` das sessões do Codex; `CommandLine` e `Path`, do Antigravity.
    const command = obj.command ?? obj.cmd ?? obj.CommandLine;
    if (Array.isArray(command) && command.every((part) => typeof part === "string")) {
      const argv = command as string[];
      // `["bash", "-lc", "comando"]`: só o comando.
      return argv.length === 3 && isShell(argv[0]!) && /^-l?c$/.test(argv[1]!) ? argv[2]! : argv.join(" ");
    }
    if (typeof command === "string") return unwrapShell(command);
    for (const key of ["file_path", "path", "Path", "pattern", "url", "query", "description"]) {
      if (typeof obj[key] === "string") return obj[key] as string;
    }
  }
  // O patch em texto (`edit` do Oh My Pi, `apply_patch` das sessões do Codex) diz os arquivos nos cabeçalhos.
  const files = inputFiles(input);
  if (files.length === 1) return files[0]!;
  if (files.length > 1) return files.map(basename).join(", ");
  return JSON.stringify(input);
}

const isShell = (program: string) => /^(?:\S*\/)?(?:ba|z|da|k)?sh$/.test(program);

/** `/usr/bin/zsh -lc "cat a && ls"` vira `cat a && ls`: o embrulho do shell (como o Codex manda) é ruído. */
function unwrapShell(command: string): string {
  // Um comando de uma palavra só vem sem aspas; com mais de uma, o shell só rodaria a primeira.
  const bare = /^(\S+)\s+-l?c\s+([^\s'"\\]+)$/.exec(command.trim());
  if (bare && isShell(bare[1]!)) return bare[2]!;
  const match = /^(\S+)\s+-l?c\s+(["'])([\s\S]*)\2\s*$/.exec(command.trim());
  if (!match || !isShell(match[1]!)) return command;
  const body = match[3]!;
  return match[2] === '"' ? body.replace(/\\(["\\$`])/g, "$1") : body.replace(/'\\''/g, "'");
}

/** Tamanho em bytes com a unidade adequada (kB, MB, GB), no idioma ativo. */
export function bytes(n: number): string {
  const units = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
  let value = n;
  let i = 0;
  // Compara já arredondado (de 10 para cima não há casas): 999 999 bytes é "1 MB", não "1.000 kB".
  while (Math.round(value) >= 1000 && i < units.length - 1) {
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

/** Porcentagem já em 0–100 (passa de 100 na CPU com vários núcleos): uma casa abaixo de 10. */
export function percent(value: number): string {
  return new Intl.NumberFormat(i18n.resolvedLanguage, {
    style: "percent",
    maximumFractionDigits: Math.abs(value) < 10 ? 1 : 0,
  }).format(value / 100);
}
