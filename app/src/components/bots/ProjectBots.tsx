// "Bots e agendamentos deste projeto" na visão do projeto: os bots que rodam aqui ou o alcançam por vínculo e os
// agendamentos com alvo nele, com "Pedir" e "Novo agendamento" já apontados para o projeto.
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { BotMessageSquareIcon, CalendarPlusIcon, ListTodoIcon, PlusIcon } from "lucide-react";
import type { Avatar, Project, Schedule } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { projectBots, projectSchedules } from "@/lib/bot-origin";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useBots, useSchedules } from "@/lib/daemon";
import { dateTime, fromNow } from "@/lib/format";
import { nextRunOf, recurrenceText } from "@/lib/schedules";
import { useNow } from "@/hooks/use-now";

const SMALL = "h-7 px-2 text-xs";

export function ProjectBots({ project }: { project: Pick<Project, "id" | "name"> }) {
  const { t } = useTranslation();
  const bots = useBots();
  const schedules = useSchedules();
  const now = useNow(30_000);
  const mine = useMemo(() => projectBots(bots.data ?? [], project.id), [bots.data, project.id]);
  const timed = useMemo(
    () => projectSchedules(schedules.data ?? [], project.id, new Set(mine.map((m) => m.bot.id))),
    [schedules.data, project.id, mine],
  );
  // Daemon sem bots (versão antiga): o bloco some em vez de mostrar erro.
  if (bots.isError && schedules.isError) return null;
  if (!bots.isSuccess && !schedules.isSuccess) return null;
  const byId = new Map((bots.data ?? []).map((b) => [b.id, b]));

  return (
    <section aria-labelledby="pv-bots" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="pv-bots" className="text-sm font-medium">{t("botFollow.project.title")}</h2>
        <div className="flex flex-wrap items-center gap-1">
          <Button className={SMALL} onClick={() => runAction("bots.run", { projectId: project.id })}>
            <BotMessageSquareIcon aria-hidden className="size-3.5" /> {t("botFollow.askBot")}
          </Button>
          <Button className={SMALL} onClick={() => runAction("schedules.new", { projectId: project.id })}>
            <CalendarPlusIcon aria-hidden className="size-3.5" /> {t("schedules.action.new")}
          </Button>
        </div>
      </div>
      {mine.length === 0 && timed.length === 0 ? (
        <div className="flex flex-col items-start gap-2">
          <p className="text-muted-fg text-sm">{t("botFollow.project.empty")}</p>
          <Button className={SMALL} onClick={() => runAction("bots.new", { projectId: project.id })}>
            <PlusIcon aria-hidden className="size-3.5" /> {t("bots.action.new")}
          </Button>
        </div>
      ) : (
        <>
          {mine.length > 0 && (
            <ul aria-label={t("botFollow.project.bots")} className="flex flex-col gap-1 text-sm">
              {mine.map(({ bot, role }) => (
                <li key={bot.id} className="flex min-w-0 items-center gap-2">
                  <EntityAvatar avatar={bot.avatar} name={bot.name} size="sm" />
                  <Link to="/bots/$botId" params={{ botId: bot.id }} className="min-w-0 truncate font-medium">{bot.name}</Link>
                  <span className="text-muted-fg shrink-0 text-xs">
                    {t(`botFollow.project.${role}`)}
                    {bot.paused && ` · ${t("botFollow.project.paused")}`}
                  </span>
                  <Button className={cx(SMALL, "ms-auto shrink-0")} aria-label={t("bots.card.ask", { name: bot.name })}
                    onClick={() => runAction("bots.run", { botId: bot.id, projectId: project.id })}>
                    {t("bots.ask.submit")}
                  </Button>
                </li>
              ))}
            </ul>
          )}
          {timed.length > 0 && (
            <ul aria-label={t("botFollow.project.schedules")} className="flex flex-col gap-1 text-sm">
              {timed.map((schedule) => (
                <ScheduleLine key={schedule.id} schedule={schedule} now={now} bot={schedule.target.kind === "bot" ? byId.get(schedule.target.bot_id) : undefined} />
              ))}
            </ul>
          )}
        </>
      )}
    </section>
  );
}

function ScheduleLine({ schedule, bot, now }: { schedule: Schedule; bot?: { avatar?: Avatar | null; name: string }; now: number }) {
  const { t } = useTranslation();
  const next = nextRunOf(schedule);
  return (
    <li className={cx("flex min-w-0 items-center gap-2", !schedule.enabled && "opacity-70")}>
      {bot ? (
        <EntityAvatar avatar={bot.avatar} name={bot.name} size="sm" />
      ) : (
        <span aria-hidden className="bg-muted text-muted-fg inline-flex size-6 shrink-0 items-center justify-center rounded-sm">
          <ListTodoIcon aria-hidden className="size-3.5" />
        </span>
      )}
      <Link to="/schedules" className="min-w-0 truncate">{schedule.name}</Link>
      <span className="text-muted-fg min-w-0 truncate text-xs" title={recurrenceText(t, schedule.recurrence)}>
        {bot ? bot.name : schedule.target.kind === "workflow" ? t("botFollow.project.workflowTarget") : t("botFollow.project.taskTarget")} · {recurrenceText(t, schedule.recurrence)}
      </span>
      <span className="text-muted-fg ms-auto shrink-0 text-xs tabular-nums" title={next ? dateTime(next) : undefined}>
        {next
          ? t("botFollow.project.next", { when: fromNow(next, now) })
          : t(schedule.enabled ? "botFollow.project.noNext" : "botFollow.project.off")}
      </span>
    </li>
  );
}
