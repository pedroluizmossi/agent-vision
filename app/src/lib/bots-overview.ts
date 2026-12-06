// O que as listas da área de bots resumem: os gatilhos ligados de um bot, em pílulas curtas, e o resumo dos
// agendamentos. Só apresentação: o que dispara e quando quem decide é o daemon.
import type { TFunction } from "i18next";
import type { Bot, Schedule, TriggerEvent } from "@/api";
import { nextRunOf, recurrenceText, targetsBot } from "@/lib/schedules";

const EVENTS: readonly TriggerEvent[] = ["pull_opened", "pull_updated", "pull_merged", "task_failed", "work_item_added"];

export type TriggerChip =
  | { key: string; kind: TriggerEvent; text: string; hint: string }
  | { key: string; kind: "schedule"; text: string; hint: string };

/**
 * Os gatilhos ligados do bot: um por evento (dois gatilhos no mesmo evento viram uma pílula) e um por
 * agendamento ligado que o roda, do mais próximo ao mais distante. O pedido direto, que sempre vale, fica de fora.
 */
export function triggerChips(t: TFunction, bot: Pick<Bot, "id" | "triggers">, schedules: readonly Schedule[]): TriggerChip[] {
  const pulls = EVENTS.flatMap((event): TriggerChip[] => {
    const on = (bot.triggers ?? []).filter((trigger) => trigger.enabled && trigger.event === event);
    if (on.length === 0) return [];
    const actions = [...new Set(on.map((trigger) => t(`bots.trigger.actionName.${trigger.action}`)))];
    return [{ key: event, kind: event, text: t(`bots.source.${event}`), hint: `${t(`bots.trigger.event.${event}`)}: ${actions.join(", ")}` }];
  });
  const timed = schedules
    .filter((schedule) => schedule.enabled && targetsBot(schedule, bot.id))
    .sort((a, b) => order(a) - order(b))
    .map((schedule): TriggerChip => ({ key: schedule.id, kind: "schedule", text: recurrenceText(t, schedule.recurrence), hint: schedule.name }));
  return [...pulls, ...timed];
}

const order = (schedule: Schedule) => {
  const next = nextRunOf(schedule);
  return next ? Date.parse(next) : Number.MAX_SAFE_INTEGER;
};

/** Quantos agendamentos estão ligados e qual roda primeiro. */
export function schedulesOverview(schedules: readonly Schedule[]): { enabled: number; next: Schedule | null } {
  const enabled = schedules.filter((schedule) => schedule.enabled);
  const next = enabled.filter((schedule) => nextRunOf(schedule)).sort((a, b) => order(a) - order(b))[0] ?? null;
  return { enabled: enabled.length, next };
}

export type ScheduleGroup = "bot" | "task";

/** Os agendamentos de bots e os de tarefas, cada grupo na ordem que chegou; grupo vazio fica de fora. */
export function groupSchedules(schedules: readonly Schedule[]): { group: ScheduleGroup; schedules: Schedule[] }[] {
  return (["bot", "task"] as const)
    .map((group) => ({ group, schedules: schedules.filter((schedule) => schedule.target.kind === group) }))
    .filter((entry) => entry.schedules.length > 0);
}
