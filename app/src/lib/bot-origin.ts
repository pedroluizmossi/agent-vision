// Os bots onde o usuário já olha (ADR 0034): de onde veio uma tarefa aberta por um bot ou por um agendamento, lido
// só da `meta` que o daemon grava (`bot.id`, `bot.name`, `bot.source`, `bot.pull`, `bot.task`,
// `bot.item_provider`, `bot.item_id`, `bot.item_url`, `bot.plugin_event`, `bot.plugin_url`, `schedule.id`, `schedule.name`), e quais bots e agendamentos tocam um projeto. Nada aqui consulta o daemon.
import type { TFunction } from "i18next";
import type { Bot, Schedule, Task } from "@/api";
import { itemNumber } from "@/lib/work-item-sources";

export type OriginKind = "manual" | "schedule" | "pull_opened" | "pull_updated" | "pull_merged" | "task_failed" | "work_item_added" | "plugin_event";

export interface TaskOrigin {
  kind: OriginKind;
  /** Ausente: tarefa comum de um agendamento, sem bot. */
  botId?: string;
  /** O nome gravado na abertura (o bot pode ter mudado de nome depois). */
  botName?: string;
  scheduleId?: string;
  scheduleName?: string;
  pullUrl?: string;
  pullNumber?: number;
  /** `task_failed`: a tarefa que falhou. */
  failedTaskId?: string;
  /** `work_item_added`: o item novo. */
  itemProvider?: string;
  itemId?: string;
  itemUrl?: string;
  /** `plugin_event`: o nome do evento (`Sentry: Alerta novo`) e o endereço dele. */
  pluginEvent?: string;
  pluginUrl?: string;
}

const EVENT_SOURCES = new Set(["pull_opened", "pull_updated", "pull_merged", "task_failed", "work_item_added", "plugin_event"]);

const text = (value: string | undefined) => (value?.trim() ? value.trim() : undefined);

/** O número do PR no fim do endereço (`.../pull/12`, `.../pullrequest/12`). */
export function pullNumber(url: string | undefined): number | undefined {
  const match = url ? /\/pull(?:request)?\/(\d+)(?:[/?#]|$)/.exec(url) : null;
  return match ? Number(match[1]) : undefined;
}

/** A origem da tarefa, ou `null` se ninguém além do usuário a abriu. */
export function taskOrigin(task: Pick<Task, "meta">): TaskOrigin | null {
  const meta = task.meta ?? {};
  const botId = text(meta["bot.id"]);
  const scheduleId = text(meta["schedule.id"]);
  if (!botId && !scheduleId) return null;
  const source = meta["bot.source"];
  const pullUrl = text(meta["bot.pull"]);
  const kind: OriginKind = scheduleId || source === "schedule"
    ? "schedule"
    : source && EVENT_SOURCES.has(source)
      ? (source as OriginKind)
      : "manual";
  return {
    kind,
    botId,
    botName: text(meta["bot.name"]),
    scheduleId,
    scheduleName: text(meta["schedule.name"]),
    pullUrl,
    pullNumber: pullNumber(pullUrl),
    failedTaskId: text(meta["bot.task"]),
    itemProvider: text(meta["bot.item_provider"]),
    itemId: text(meta["bot.item_id"]),
    itemUrl: text(meta["bot.item_url"]),
    pluginEvent: text(meta["bot.plugin_event"]),
    pluginUrl: text(meta["bot.plugin_url"]),
  };
}

/** Só as tarefas abertas por um bot (as de agendamento sem bot ficam de fora). */
export const botIdOf = (task: Pick<Task, "meta">) => text(task.meta?.["bot.id"]);

/** "Pedido a Revisor", "Agendamento Relatório diário", "PR #12 aberto", "Tarefa que falhou", "Item novo #7". */
export function originLabel(t: TFunction, origin: TaskOrigin, botName: string): string {
  switch (origin.kind) {
    case "manual":
      return t("botOrigin.manual", { bot: botName });
    case "schedule":
      return t("botOrigin.schedule", { schedule: origin.scheduleName ?? t("botOrigin.unnamedSchedule") });
    case "task_failed":
      return t("botOrigin.task_failed");
    case "work_item_added":
      return origin.itemId ? t("botOrigin.work_item_added", { item: origin.itemProvider ? itemNumber(origin.itemProvider, origin.itemId) : origin.itemId }) : t("botOrigin.work_item_addedNoId");
    case "plugin_event":
      return origin.pluginEvent ?? t("bots.source.plugin_event");
    default:
      return origin.pullNumber != null
        ? t(`botOrigin.${origin.kind}`, { number: origin.pullNumber })
        : t(`botOrigin.${origin.kind}NoNumber`);
  }
}

export type ProjectBotRole = "home" | "linked";

/** Os bots que rodam no projeto (casa, ou origem do primeiro vínculo sem casa) e os que só o alcançam por vínculo. */
export function projectBots(bots: readonly Bot[], projectId: string): { bot: Bot; role: ProjectBotRole }[] {
  const found: { bot: Bot; role: ProjectBotRole }[] = [];
  for (const bot of bots) {
    const home = bot.home_project ?? bot.links[0]?.from_project ?? null;
    if (home === projectId) found.push({ bot, role: "home" });
    else if (bot.links.some((l) => l.from_project === projectId || l.to_project === projectId)) found.push({ bot, role: "linked" });
  }
  // Os que rodam aqui primeiro; dentro de cada grupo, pelo nome.
  return found.sort((a, b) => Number(a.role !== "home") - Number(b.role !== "home") || a.bot.name.localeCompare(b.bot.name));
}

/** Os agendamentos de tarefa ou workflow com alvo no projeto e os dos bots que tocam o projeto. */
export function projectSchedules(schedules: readonly Schedule[], projectId: string, botIds: ReadonlySet<string>): Schedule[] {
  return schedules.filter((s) => (s.target.kind === "bot" ? botIds.has(s.target.bot_id) : s.target.project_id === projectId));
}
