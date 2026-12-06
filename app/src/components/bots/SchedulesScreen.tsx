import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { PencilIcon, PlayIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { Schedule } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { BotsArea, PRIMARY } from "@/components/bots/BotsArea";
import { ProjectIcon } from "@/components/ProjectIcon";
import { StatusBadge } from "@/components/StatusBadge";
import { runCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { useBots, useDeleteSchedule, usePresets, useProjects, useRunScheduleNow, useSaveSchedule, useSchedules, useTask } from "@/lib/daemon";
import { projectName } from "@/lib/docbot";
import { dateTime, fromNow, relative } from "@/lib/format";
import { nextRunOf, recurrenceText, scheduleInputOf } from "@/lib/schedules";
import { useNow } from "@/hooks/use-now";

/** `#/schedules`: todos os agendamentos do app (bots e tarefas), com a próxima execução e a última. */
export function SchedulesScreen() {
  const { t } = useTranslation();
  const schedules = useSchedules();
  const list = [...(schedules.data ?? [])].sort((a, b) => sortKey(a) - sortKey(b) || a.name.localeCompare(b.name));
  return (
    <BotsArea
      title={t("schedules.screen.title")}
      subtitle={t("schedules.screen.subtitle")}
      actions={(
        <Button onClick={() => runCommand("schedule-edit")} className={PRIMARY}>
          <PlusIcon aria-hidden className="size-4" /> <span>{t("schedules.action.new")}</span>
        </Button>
      )}
    >
      {schedules.isError ? (
        <p role="alert" className="text-failed text-sm">{schedules.error.message}</p>
      ) : schedules.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("schedules.screen.empty")}</p>
      ) : (
        <ul aria-label={t("schedules.screen.list")} className="border-line divide-line flex flex-col divide-y rounded-lg border">
          {list.map((schedule) => <ScheduleRow key={schedule.id} schedule={schedule} />)}
        </ul>
      )}
    </BotsArea>
  );
}

/** Os ligados primeiro, pela próxima execução; os desligados no fim. */
const sortKey = (schedule: Schedule) => {
  const next = nextRunOf(schedule);
  return next ? Date.parse(next) : Number.MAX_SAFE_INTEGER;
};

function ScheduleRow({ schedule }: { schedule: Schedule }) {
  const { t } = useTranslation();
  const now = useNow(30_000);
  const save = useSaveSchedule();
  const run = useRunScheduleNow();
  const next = nextRunOf(schedule);
  return (
    <li aria-label={schedule.name} className={cx("flex flex-wrap items-start gap-x-4 gap-y-2 px-4 py-3", !schedule.enabled && "opacity-70")}>
      <Switch
        aria-label={t("schedules.row.toggle", { name: schedule.name })}
        checked={schedule.enabled}
        disabled={save.isPending}
        onCheckedChange={(enabled) => save.mutate({ id: schedule.id, input: { ...scheduleInputOf(schedule), enabled } })}
        className="mt-0.5"
      >
        <SwitchThumb />
      </Switch>
      <div className="flex min-w-[14rem] flex-1 flex-col gap-1">
        <span className="text-sm font-medium">{schedule.name}</span>
        <span className="text-sm">{recurrenceText(t, schedule.recurrence)}</span>
        <ScheduleTargetLine schedule={schedule} />
      </div>
      <dl className="text-muted-fg grid min-w-[12rem] grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-xs">
        <dt>{t("schedules.row.next")}</dt>
        <dd className="tabular-nums" title={next ? dateTime(next) : undefined}>
          {next ? fromNow(next, now) : schedule.enabled ? t("schedules.row.noNext") : t("schedules.row.off")}
        </dd>
        <dt>{t("schedules.row.last")}</dt>
        <dd className="flex flex-wrap items-center gap-x-2 tabular-nums">
          {schedule.last_run ? <span title={dateTime(schedule.last_run)}>{relative(schedule.last_run, now)}</span> : t("bots.card.never")}
          {schedule.last_task && <LastTask id={schedule.last_task} />}
        </dd>
      </dl>
      <div className="flex items-center gap-1">
        <Button disabled={run.isPending} onClick={() => run.mutate(schedule.id)}>
          <PlayIcon aria-hidden className="size-4" /> <span>{t("schedules.row.runNow")}</span>
        </Button>
        <Button aria-label={t("schedules.row.edit", { name: schedule.name })} title={t("schedules.row.edit", { name: schedule.name })}
          onClick={() => runCommand("schedule-edit", { scheduleId: schedule.id })}>
          <PencilIcon aria-hidden className="size-4" />
        </Button>
        <DeleteSchedule schedule={schedule} />
      </div>
      {schedule.last_error && <p className="text-failed basis-full text-xs break-words">{schedule.last_error}</p>}
      {save.error && <p role="alert" className="text-failed basis-full text-xs">{save.error.message}</p>}
      {run.error && <p role="alert" className="text-failed basis-full text-xs">{run.error.message}</p>}
    </li>
  );
}

/** O alvo: o bot (com o avatar) ou o projeto e o preset da tarefa, com o pedido. */
export function ScheduleTargetLine({ schedule }: { schedule: Pick<Schedule, "target"> }) {
  const { t } = useTranslation();
  const bots = useBots().data;
  const projects = useProjects().data;
  const presets = usePresets().data;
  const { target } = schedule;
  const prompt = target.prompt.trim();
  if (target.kind === "bot") {
    const bot = bots?.find((b) => b.id === target.bot_id);
    const name = bot?.name ?? t("schedules.row.missingBot");
    return (
      <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-1.5 text-xs">
        <EntityAvatar avatar={bot?.avatar} name={name} size="xs" />
        {bot ? <Link to="/bots/$botId" params={{ botId: bot.id }} className="hover:text-primary font-medium">{name}</Link> : <span>{name}</span>}
        {prompt && <span className="min-w-0 truncate" title={prompt}>· {prompt}</span>}
      </span>
    );
  }
  const project = projectName(projects, target.project_id);
  const preset = presets?.find((p) => p.id === target.preset_id);
  return (
    <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-1.5 text-xs">
      <ProjectIcon name={project} className="size-3.5" /> <span className="font-medium">{project}</span>
      <span>· {preset ? preset.name : t("schedules.row.defaultAgent")}</span>
      {prompt && <span className="min-w-0 truncate" title={prompt}>· {prompt}</span>}
    </span>
  );
}

/** O estado da tarefa da última execução, ao vivo (o barramento atualiza o cache da tarefa). */
function LastTask({ id }: { id: string }) {
  const { t } = useTranslation();
  const task = useTask(id);
  if (!task.data) return null;
  return (
    <Link to="/tasks/$taskId" params={{ taskId: id }} className="no-underline" aria-label={t("schedules.row.openLast")}>
      <StatusBadge status={task.data.status} />
    </Link>
  );
}

function DeleteSchedule({ schedule }: { schedule: Schedule }) {
  const { t } = useTranslation();
  const remove = useDeleteSchedule();
  const [open, setOpen] = useState(false);
  return (
    <AlertDialog open={open} onOpenChange={setOpen}>
      <AlertDialogTrigger aria-label={t("schedules.row.delete", { name: schedule.name })} title={t("schedules.row.delete", { name: schedule.name })}>
        <Trash2Icon aria-hidden className="size-4" />
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("schedules.delete.title", { name: schedule.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("schedules.delete.hint")}</AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={t("schedules.delete.title", { name: schedule.name })}
            onClick={() => void remove.mutateAsync(schedule.id).then(() => setOpen(false), () => undefined)}>
            {t("schedules.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
