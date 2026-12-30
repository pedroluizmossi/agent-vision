// Agendamentos (ADR 0034): regras puras do app. A recorrência em frase, o rascunho do editor e o que impede
// salvar repetem a regra do daemon (`crates/core/src/schedules.rs`) só para avisar antes; quem decide e calcula
// as próximas datas é o daemon (`POST /schedules/preview`).
import type { TFunction } from "i18next";
import type { Recurrence, Schedule, ScheduleInput, ScheduleTarget, WorkflowInfo } from "@/api";
import { missingInputs } from "@/lib/workflows";
import { dateTimeShort } from "@/lib/format";
import i18n from "@/lib/i18n";

/** Prefixo das consultas de agendamentos no cache do Query. */
export const SCHEDULES_KEY = ["schedules"] as const;

export const MAX_SCHEDULE_NAME = 60;
/** Intervalo mínimo e máximo, em minutos (15 min a 7 dias), como o daemon. */
export const MIN_INTERVAL = 15;
export const MAX_INTERVAL = 7 * 24 * 60;
export const MAX_MONTH_DAY = 28;
/** 1 = segunda … 7 = domingo, como o daemon. */
export const WEEKDAYS = [1, 2, 3, 4, 5, 6, 7] as const;
export const WORKDAYS = [1, 2, 3, 4, 5];
export const WEEKEND = [6, 7];

export type RecurrenceKind = Recurrence["every"];
export const RECURRENCE_KINDS: readonly RecurrenceKind[] = ["once", "interval", "daily", "monthly"];

/** Unidade em que o editor mostra o intervalo. */
export type IntervalUnit = "minutes" | "hours" | "days";
export const INTERVAL_UNITS: readonly IntervalUnit[] = ["minutes", "hours", "days"];
const UNIT_MINUTES: Record<IntervalUnit, number> = { minutes: 1, hours: 60, days: 1440 };

/** A maior unidade que divide o intervalo: 120 min aparecem como 2 horas. */
export function intervalParts(minutes: number): { value: number; unit: IntervalUnit } {
  if (minutes > 0 && minutes % 1440 === 0) return { value: minutes / 1440, unit: "days" };
  if (minutes > 0 && minutes % 60 === 0) return { value: minutes / 60, unit: "hours" };
  return { value: minutes, unit: "minutes" };
}

export const intervalMinutes = (value: number, unit: IntervalUnit) => Math.round(value * UNIT_MINUTES[unit]);

export const isValidTime = (time: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(time);

/** Dias sem repetição e em ordem; os sete dias valem como "todo dia" (lista vazia, como o daemon guarda). */
export function normalizeWeekdays(days: readonly number[]): number[] {
  const set = [...new Set(days)].filter((d) => Number.isInteger(d) && d >= 1 && d <= 7).sort((a, b) => a - b);
  return set.length === 7 ? [] : set;
}

const sameDays = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((d, i) => d === b[i]);

export type RecurrenceProblem = "interval" | "time" | "day" | "at" | "past";

/**
 * O que torna a recorrência inválida; `now` só pesa na data única, que não pode ter passado (como o daemon, sem
 * folga: o minuto atual já passou). `checkPast: false` aceita a data passada (agendamento desligado ou que não
 * mudou de recorrência, que o daemon também aceita).
 */
export function recurrenceProblem(recurrence: Recurrence, now = Date.now(), checkPast = true): RecurrenceProblem | null {
  switch (recurrence.every) {
    case "once": {
      const at = Date.parse(recurrence.at);
      if (!Number.isFinite(at)) return "at";
      return checkPast && at <= now ? "past" : null;
    }
    case "interval":
      return Number.isInteger(recurrence.minutes) && recurrence.minutes >= MIN_INTERVAL && recurrence.minutes <= MAX_INTERVAL
        ? null
        : "interval";
    case "daily":
      return isValidTime(recurrence.time) ? null : "time";
    case "monthly":
      if (!Number.isInteger(recurrence.day) || recurrence.day < 1 || recurrence.day > MAX_MONTH_DAY) return "day";
      return isValidTime(recurrence.time) ? null : "time";
  }
}

const capitalize = (text: string) => text.charAt(0).toLocaleUpperCase(i18n.resolvedLanguage) + text.slice(1);

/**
 * A recorrência em linguagem simples ("Dias úteis às 09:00", "A cada 2 horas", "Toda segunda às 09:00"). A hora
 * diária e mensal é a do computador onde o daemon roda.
 */
export function recurrenceText(t: TFunction, recurrence: Recurrence): string {
  switch (recurrence.every) {
    case "once":
      return t("schedules.recurrence.once", { date: dateTimeShort(recurrence.at) });
    case "interval": {
      const { value, unit } = intervalParts(recurrence.minutes);
      return t(`schedules.recurrence.interval.${unit}`, { count: value });
    }
    case "daily": {
      const days = normalizeWeekdays(recurrence.weekdays);
      const time = recurrence.time;
      if (days.length === 0) return t("schedules.recurrence.everyDay", { time });
      if (sameDays(days, WORKDAYS)) return t("schedules.recurrence.workdays", { time });
      if (sameDays(days, WEEKEND)) return t("schedules.recurrence.weekend", { time });
      if (days.length === 1) return t(`schedules.recurrence.weekly.${days[0]}`, { time });
      const names = days.map((d) => t(`schedules.weekday.${d}`));
      const list = new Intl.ListFormat(i18n.resolvedLanguage, { style: "long", type: "conjunction" }).format(names);
      return t("schedules.recurrence.someDays", { days: capitalize(list), time });
    }
    case "monthly":
      return t("schedules.recurrence.monthly", { day: recurrence.day, time: recurrence.time });
  }
}

/** Próxima hora cheia a partir de uma hora adiante (às 10:59, 12:00, e não 11:00), em ISO. */
export function nextFullHour(now = Date.now()): string {
  const d = new Date(now + 60 * 60_000);
  if (d.getMinutes() || d.getSeconds() || d.getMilliseconds()) d.setHours(d.getHours() + 1, 0, 0, 0);
  return d.toISOString();
}

/** A recorrência que o editor mostra ao trocar de tipo, aproveitando a hora já escolhida. */
export function defaultRecurrence(kind: RecurrenceKind, from?: Recurrence, now = Date.now()): Recurrence {
  const time = from && "time" in from ? from.time : "09:00";
  switch (kind) {
    case "once":
      return { every: "once", at: nextFullHour(now) };
    case "interval":
      return { every: "interval", minutes: 60 };
    case "daily":
      return { every: "daily", time, weekdays: [...WORKDAYS] };
    case "monthly":
      return { every: "monthly", day: 1, time };
  }
}

/** Instante ISO para o `datetime-local` (hora local, sem segundos). */
export function toLocalInput(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** O valor do `datetime-local` (hora local) em ISO; vazio ou inválido fica vazio. */
export function fromLocalInput(value: string): string {
  const d = new Date(value);
  return value && !Number.isNaN(d.getTime()) ? d.toISOString() : "";
}

export function emptySchedule(target?: ScheduleTarget, now = Date.now()): ScheduleInput {
  return {
    name: "",
    enabled: true,
    recurrence: defaultRecurrence("daily", undefined, now),
    target: target ?? { kind: "task", project_id: "", preset_id: null, prompt: "" },
    catch_up: false,
    skip_if_running: true,
  };
}

export function scheduleInputOf(schedule: Schedule): ScheduleInput {
  const { name, enabled, recurrence, target, catch_up, skip_if_running } = schedule;
  return { name, enabled, recurrence, target, catch_up, skip_if_running };
}

export type ScheduleProblem =
  | { kind: "name" }
  | { kind: "recurrence"; problem: RecurrenceProblem }
  | { kind: "bot" }
  | { kind: "project" }
  | { kind: "prompt" }
  | { kind: "workflow" }
  /** Falta uma entrada obrigatória do workflow. */
  | { kind: "inputs" };

/** O pedido escrito do alvo; um workflow não tem: tem entradas. */
export const targetPrompt = (target: ScheduleTarget): string => (target.kind === "workflow" ? "" : target.prompt.trim());

/**
 * O que impede salvar, na ordem do editor. Pedido vazio só vale para bot (a missão basta). `saved`: a recorrência
 * já gravada (editando) e `savedEnabled`, se ela estava ligada; como no daemon, a data passada conta com o agendamento
 * ligado e a recorrência mudada, ou ao religar um que estava desligado. `workflows`: a biblioteca, para conferir as entradas.
 */
export function scheduleProblems(input: ScheduleInput, now = Date.now(), saved?: Recurrence, savedEnabled = true, workflows?: readonly WorkflowInfo[]): ScheduleProblem[] {
  const problems: ScheduleProblem[] = [];
  const name = input.name.trim();
  if (name === "" || [...name].length > MAX_SCHEDULE_NAME) problems.push({ kind: "name" });
  const checkPast = input.enabled !== false && (!saved || !savedEnabled || JSON.stringify(saved) !== JSON.stringify(input.recurrence));
  const recurrence = recurrenceProblem(input.recurrence, now, checkPast);
  if (recurrence) problems.push({ kind: "recurrence", problem: recurrence });
  if (input.target.kind === "bot") {
    if (!input.target.bot_id) problems.push({ kind: "bot" });
  } else {
    if (!input.target.project_id) problems.push({ kind: "project" });
    if (input.target.kind === "workflow") {
      const workflow = workflows?.find((w) => w.name === (input.target as { workflow: string }).workflow);
      if (!input.target.workflow || (workflows && !workflow)) problems.push({ kind: "workflow" });
      else if (workflow && missingInputs(workflow.inputs, input.target.inputs).length > 0) problems.push({ kind: "inputs" });
    } else if (!input.target.prompt.trim()) problems.push({ kind: "prompt" });
  }
  return problems;
}

/** Agendamento ligado e com próxima data: o que a lista mostra como "próxima". */
export const nextRunOf = (schedule: Pick<Schedule, "enabled" | "next_run">) => (schedule.enabled ? schedule.next_run : null);

/** O agendamento roda o bot? (para a lista do bot e o resumo). */
export const targetsBot = (schedule: Pick<Schedule, "target">, botId: string) =>
  schedule.target.kind === "bot" && schedule.target.bot_id === botId;

/** O agendamento mais próximo entre os ligados, para o cartão do bot. */
export function soonest(schedules: readonly Pick<Schedule, "enabled" | "next_run">[]): string | null {
  return schedules
    .map(nextRunOf)
    .filter((at): at is string => !!at)
    .sort((a, b) => Date.parse(a) - Date.parse(b))[0] ?? null;
}

/** Quantos dias a linha do tempo da Agenda mostra. */
export const AGENDA_DAYS = 7;

/** Um dia da linha do tempo: cada agendamento com as horas em que roda naquele dia, na ordem da primeira. */
export interface AgendaDay {
  /** O dia local (`AAAA-MM-DD`). */
  day: string;
  /** Quantos dias depois de hoje (0 = hoje). */
  offset: number;
  items: { scheduleId: string; times: string[] }[];
}

/** O dia local de um instante, como `AAAA-MM-DD` (sem passar pelo idioma). */
function localDayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** As execuções da agenda (`GET /schedules/agenda`, já em ordem) agrupadas por dia local e, dentro dele, por agendamento. */
export function agendaDays(entries: readonly { schedule_id: string; at: string }[], now: number): AgendaDay[] {
  const today = new Date(now).setHours(0, 0, 0, 0);
  const days = new Map<string, AgendaDay>();
  for (const entry of entries) {
    const at = Date.parse(entry.at);
    if (!Number.isFinite(at)) continue;
    const key = localDayKey(at);
    let day = days.get(key);
    if (!day) {
      day = { day: key, offset: Math.round((new Date(at).setHours(0, 0, 0, 0) - today) / 86_400_000), items: [] };
      days.set(key, day);
    }
    let item = day.items.find((i) => i.scheduleId === entry.schedule_id);
    if (!item) {
      item = { scheduleId: entry.schedule_id, times: [] };
      day.items.push(item);
    }
    item.times.push(entry.at);
  }
  return [...days.values()];
}
