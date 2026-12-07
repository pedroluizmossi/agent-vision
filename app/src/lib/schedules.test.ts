import { afterEach, expect, test } from "vitest";
import i18n from "@/lib/i18n";
import {
  agendaDays,
  defaultRecurrence,
  emptySchedule,
  fromLocalInput,
  nextFullHour,
  intervalMinutes,
  intervalParts,
  normalizeWeekdays,
  recurrenceProblem,
  recurrenceText,
  scheduleProblems,
  soonest,
  toLocalInput,
} from "@/lib/schedules";

afterEach(async () => {
  await i18n.changeLanguage("en");
});

test("a recorrência vira uma frase em português", async () => {
  await i18n.changeLanguage("pt-BR");
  const t = i18n.t.bind(i18n);
  expect(recurrenceText(t, { every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] })).toBe("Dias úteis às 09:00");
  expect(recurrenceText(t, { every: "daily", time: "09:00", weekdays: [] })).toBe("Todo dia às 09:00");
  // Os sete dias valem como "todo dia".
  expect(recurrenceText(t, { every: "daily", time: "07:30", weekdays: [7, 6, 5, 4, 3, 2, 1] })).toBe("Todo dia às 07:30");
  expect(recurrenceText(t, { every: "daily", time: "18:00", weekdays: [6, 7] })).toBe("Fins de semana às 18:00");
  expect(recurrenceText(t, { every: "daily", time: "09:00", weekdays: [1] })).toBe("Toda segunda às 09:00");
  expect(recurrenceText(t, { every: "daily", time: "09:00", weekdays: [6] })).toBe("Todo sábado às 09:00");
  expect(recurrenceText(t, { every: "daily", time: "09:00", weekdays: [5, 1, 3] })).toBe("Segunda, quarta e sexta às 09:00");
  expect(recurrenceText(t, { every: "interval", minutes: 15 })).toBe("A cada 15 minutos");
  expect(recurrenceText(t, { every: "interval", minutes: 120 })).toBe("A cada 2 horas");
  expect(recurrenceText(t, { every: "interval", minutes: 60 })).toBe("A cada hora");
  expect(recurrenceText(t, { every: "interval", minutes: 2880 })).toBe("A cada 2 dias");
  expect(recurrenceText(t, { every: "interval", minutes: 90 })).toBe("A cada 90 minutos");
  expect(recurrenceText(t, { every: "monthly", day: 5, time: "08:15" })).toBe("Todo dia 5 do mês às 08:15");
  expect(recurrenceText(t, { every: "once", at: "2026-12-24T12:00:00Z" })).toMatch(/^Uma vez, em .*2026/);
});

test("a recorrência em inglês", async () => {
  await i18n.changeLanguage("en");
  const t = i18n.t.bind(i18n);
  expect(recurrenceText(t, { every: "daily", time: "09:00", weekdays: [2, 4] })).toBe("Tuesday and Thursday at 09:00");
  expect(recurrenceText(t, { every: "interval", minutes: 30 })).toBe("Every 30 minutes");
  expect(recurrenceText(t, { every: "monthly", day: 1, time: "09:00" })).toBe("Monthly on day 1 at 09:00");
});

test("dias da semana sem repetição e em ordem; os sete viram lista vazia", () => {
  expect(normalizeWeekdays([3, 1, 3, 9, 0])).toEqual([1, 3]);
  expect(normalizeWeekdays([1, 2, 3, 4, 5, 6, 7])).toEqual([]);
  expect(normalizeWeekdays([])).toEqual([]);
});

test("o intervalo aparece na maior unidade que o divide", () => {
  expect(intervalParts(45)).toEqual({ value: 45, unit: "minutes" });
  expect(intervalParts(180)).toEqual({ value: 3, unit: "hours" });
  expect(intervalParts(1440)).toEqual({ value: 1, unit: "days" });
  expect(intervalMinutes(2, "hours")).toBe(120);
  expect(intervalMinutes(1, "days")).toBe(1440);
});

test("a recorrência inválida aponta o que falta, com os limites do daemon", () => {
  const now = Date.parse("2026-12-06T12:00:00Z");
  expect(recurrenceProblem({ every: "interval", minutes: 10 })).toBe("interval");
  expect(recurrenceProblem({ every: "interval", minutes: 15 })).toBeNull();
  expect(recurrenceProblem({ every: "interval", minutes: 7 * 1440 + 1 })).toBe("interval");
  expect(recurrenceProblem({ every: "daily", time: "25:00", weekdays: [] })).toBe("time");
  expect(recurrenceProblem({ every: "daily", time: "9:00", weekdays: [] })).toBe("time");
  expect(recurrenceProblem({ every: "monthly", day: 29, time: "09:00" })).toBe("day");
  expect(recurrenceProblem({ every: "monthly", day: 28, time: "23:59" })).toBeNull();
  expect(recurrenceProblem({ every: "once", at: "" }, now)).toBe("at");
  expect(recurrenceProblem({ every: "once", at: "2026-12-06T10:00:00Z" }, now)).toBe("past");
  expect(recurrenceProblem({ every: "once", at: "2026-12-07T10:00:00Z" }, now)).toBeNull();
  // Sem folga, como o daemon: o minuto atual já passou.
  expect(recurrenceProblem({ every: "once", at: "2026-12-06T12:00:00Z" }, now)).toBe("past");
  expect(recurrenceProblem({ every: "once", at: "2026-12-06T10:00:00Z" }, now, false)).toBeNull();
});

test("trocar o tipo da recorrência mantém a hora escolhida", () => {
  const now = Date.parse("2026-12-06T12:20:00Z");
  expect(defaultRecurrence("monthly", { every: "daily", time: "07:45", weekdays: [] }, now)).toEqual({ every: "monthly", day: 1, time: "07:45" });
  expect(defaultRecurrence("daily", undefined, now)).toEqual({ every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] });
  const once = defaultRecurrence("once", undefined, now);
  expect(once.every === "once" && Date.parse(once.at) > now).toBe(true);
});

test("o agendamento pede nome, alvo e, na tarefa comum, o pedido", () => {
  const base = emptySchedule();
  expect(scheduleProblems(base).map((p) => p.kind)).toEqual(["name", "project", "prompt"]);
  expect(scheduleProblems({ ...base, name: "Relatório", target: { kind: "bot", bot_id: "", prompt: "" } }).map((p) => p.kind)).toEqual(["bot"]);
  // Para um bot, o pedido pode ficar vazio: a missão basta.
  expect(scheduleProblems({ ...base, name: "Relatório", target: { kind: "bot", bot_id: "b1", prompt: "" } })).toEqual([]);
  expect(scheduleProblems({ ...base, name: "x", recurrence: { every: "interval", minutes: 5 }, target: { kind: "bot", bot_id: "b1", prompt: "" } }))
    .toEqual([{ kind: "recurrence", problem: "interval" }]);
});

test("o datetime-local vai e volta na hora local", () => {
  const iso = fromLocalInput("2026-12-24T09:30");
  expect(toLocalInput(iso)).toBe("2026-12-24T09:30");
  expect(fromLocalInput("")).toBe("");
});

test("o próximo agendamento é o mais cedo entre os ligados", () => {
  expect(soonest([
    { enabled: true, next_run: "2026-12-08T09:00:00Z" },
    { enabled: false, next_run: "2026-12-07T09:00:00Z" },
    { enabled: true, next_run: "2026-12-07T12:00:00Z" },
    { enabled: true, next_run: null },
  ])).toBe("2026-12-07T12:00:00Z");
  expect(soonest([])).toBeNull();
});

test("um \"uma vez\" que já rodou (desligado ou com a mesma data) ainda pode ser editado", () => {
  const now = Date.parse("2026-12-06T12:00:00Z");
  const once = { every: "once" as const, at: "2026-12-05T09:00:00Z" };
  const input = { ...emptySchedule(), name: "Lembrete", recurrence: once, target: { kind: "bot" as const, bot_id: "b1", prompt: "" } };
  expect(scheduleProblems({ ...input, enabled: false }, now)).toEqual([]);
  expect(scheduleProblems(input, now, once)).toEqual([]);
  // Religar um agendamento desligado com a data já passada: o daemon recusa, e o editor avisa antes.
  expect(scheduleProblems(input, now, once, false)).toEqual([{ kind: "recurrence", problem: "past" }]);
  expect(scheduleProblems(input, now, { every: "once", at: "2026-12-04T09:00:00Z" })).toEqual([{ kind: "recurrence", problem: "past" }]);
  expect(scheduleProblems(input, now)).toEqual([{ kind: "recurrence", problem: "past" }]);
});

test("a agenda agrupa por dia local e, dentro do dia, por agendamento", () => {
  const local = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m).toISOString();
  const now = new Date(2026, 11, 7, 10, 0).getTime();
  const days = agendaDays(
    [
      { schedule_id: "a", at: local(7, 12) },
      { schedule_id: "b", at: local(7, 13) },
      { schedule_id: "a", at: local(7, 18) },
      { schedule_id: "a", at: local(9, 0, 30) },
      { schedule_id: "x", at: "data ruim" },
    ],
    now,
  );
  expect(days.map((d) => [d.day, d.offset])).toEqual([["2026-12-07", 0], ["2026-12-09", 2]]);
  expect(days[0]!.items).toEqual([
    { scheduleId: "a", times: [local(7, 12), local(7, 18)] },
    { scheduleId: "b", times: [local(7, 13)] },
  ]);
  expect(days[1]!.items).toEqual([{ scheduleId: "a", times: [local(9, 0, 30)] }]);
});

test("próxima hora cheia é pelo menos uma hora adiante", () => {
  const at = new Date(2026, 11, 7, 10, 59, 30).getTime();
  expect(new Date(nextFullHour(at)).getHours()).toBe(12);
  const exact = new Date(2026, 11, 7, 10, 0, 0).getTime();
  expect(new Date(nextFullHour(exact)).getHours()).toBe(11);
});
