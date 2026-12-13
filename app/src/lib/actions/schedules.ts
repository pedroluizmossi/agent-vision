import { PencilIcon, PlayIcon, PowerIcon, Trash2Icon } from "lucide-react";
import type { Schedule } from "@/api";
import type { ActionContext, ActionDef } from "@/lib/actions";

/**
 * As operações de um agendamento, declaradas uma vez. O alvo é só dado; quem executa é o
 * `ScheduleActionHost`, dono também da confirmação de apagar.
 */
export type ScheduleTarget = { kind: "schedule"; schedule: Schedule };

export function isScheduleTarget(value: unknown): value is ScheduleTarget {
  return !!value && typeof value === "object" && "kind" in value && value.kind === "schedule"
    && "schedule" in value && !!value.schedule && typeof value.schedule === "object";
}

export const scheduleOf = ({ payload }: Pick<ActionContext, "payload">) => isScheduleTarget(payload) ? payload.schedule : undefined;

const schedule = (id: string, title: string, icon: ActionDef["icon"], order: number, extra: Partial<ActionDef> = {}): ActionDef => ({
  id, title, icon, category: "tasks", contextual: true,
  menu: { kind: "schedule", group: order < 3 ? 0 : 1, order },
  visible: (ctx) => !!scheduleOf(ctx),
  ...extra,
});

export const SCHEDULE_ACTIONS: ActionDef[] = [
  schedule("schedule.runNow", "schedules.row.runNow", PlayIcon, 0),
  // Editar abre o mesmo diálogo de "Novo agendamento", já no agendamento.
  schedule("schedule.edit", "schedules.action.edit", PencilIcon, 1),
  schedule("schedule.toggle", "contextMenu.disable", PowerIcon, 2, {
    titleFor: (ctx) => scheduleOf(ctx)?.enabled ? "contextMenu.disable" : "contextMenu.enable",
  }),
  schedule("schedule.delete", "schedules.action.delete", Trash2Icon, 3, { destructive: true }),
];
