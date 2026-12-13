import { HistoryIcon, PauseIcon, Trash2Icon } from "lucide-react";
import type { Bot } from "@/api";
import type { ActionContext, ActionDef } from "@/lib/actions";
import { isTarget } from "@/lib/action-target";

/**
 * As operações de um bot além de pedir, editar e agendar (`app-actions.ts`), declaradas uma vez. O alvo é
 * `{ kind: "bot", id, bot? }`; pausar e apagar precisam do bot carregado. Quem executa é o `BotActionHost`,
 * dono também da confirmação de apagar.
 */
export const botOf = ({ payload }: Pick<ActionContext, "payload">): Bot | undefined =>
  isTarget(payload, "bot") && payload.bot?.id === payload.id ? payload.bot : undefined;

export const BOT_ACTIONS: ActionDef[] = [
  {
    id: "bot.history", title: "bots.tab.history", icon: HistoryIcon, category: "tasks", contextual: true,
    menu: { kind: "bot", group: 1, order: 0 },
    visible: ({ payload }) => isTarget(payload, "bot"),
  },
  {
    // Pausado, o bot não dispara por gatilho nem por agendamento; pedir continua valendo.
    id: "bot.togglePause", title: "bots.action.pause", icon: PauseIcon, category: "tasks", contextual: true,
    menu: { kind: "bot", group: 1, order: 1 },
    titleFor: (ctx) => botOf(ctx)?.paused ? "bots.action.resume" : "bots.action.pause",
    visible: (ctx) => !!botOf(ctx),
  },
  {
    id: "bot.delete", title: "bots.action.delete", icon: Trash2Icon, category: "tasks", contextual: true, destructive: true,
    menu: { kind: "bot", group: 2, order: 0 },
    visible: (ctx) => !!botOf(ctx),
  },
];
