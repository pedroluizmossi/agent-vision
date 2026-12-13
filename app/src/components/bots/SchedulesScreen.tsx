import { MenuItem } from "@ui-sdk/react/menu";
import { RowMenu } from "@/components/menus/ActionMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { BotIcon, CalendarDaysIcon, ChevronDownIcon, HistoryIcon, PencilIcon, PlayIcon, PlusIcon, SquareTerminalIcon, Trash2Icon } from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { Schedule, TaskStatus } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { RunRow } from "@/components/bots/BotRuns";
import { AreaPage, PRIMARY } from "@/components/bots/BotsArea";
import { AgendaGuide } from "@/components/bots/BotsGuide";
import { ProjectIcon } from "@/components/ProjectIcon";
import { StatusBadge } from "@/components/StatusBadge";
import { runAction } from "@/lib/actions";
import { groupSchedules, schedulesOverview } from "@/lib/bots-overview";
import { cx } from "@/lib/cx";
import { useBots, useDeleteSchedule, usePresets, useProjects, useRunScheduleNow, useSaveSchedule, useScheduleAgenda, useScheduleRuns, useSchedules } from "@/lib/daemon";
import { projectName } from "@/lib/docbot";
import { dateTime, fromNow, relative, shortTime, weekdayDay, count } from "@/lib/format";
import { AGENDA_DAYS, agendaDays, nextRunOf, recurrenceText, scheduleInputOf, type AgendaDay } from "@/lib/schedules";
import { useNow } from "@/hooks/use-now";
import { defineControl } from "@/lib/control-actions";

const runNowAction = defineControl("schedulesScreen.runNow", "schedules.row.runNow");
const titleAction = defineControl("schedulesScreen.title", "schedules.history.title");
const editAction = defineControl("schedulesScreen.edit", "schedules.row.edit");
const toggleAction = defineControl("schedulesScreen.toggle", "contextMenu.actions");
const deleteAction = defineControl("schedulesScreen.delete", "schedules.row.delete");
const confirmAction = defineControl("schedulesScreen.confirm", "schedules.delete.confirm");


/** Quantas execuções o histórico de um agendamento mostra. */
const HISTORY_LIMIT = 10;

/**
 * `#/schedules`, a Agenda: os agendamentos do app inteiro (bots e tarefas comuns), com a linha do tempo dos próximos
 * dias, a próxima execução de cada um, a última e o histórico.
 */
export function SchedulesScreen() {
  const { t } = useTranslation();
  const schedules = useSchedules();
  const list = [...(schedules.data ?? [])].sort((a, b) => sortKey(a) - sortKey(b) || a.name.localeCompare(b.name));
  const groups = groupSchedules(list);
  return (
    <AreaPage
      guide={<AgendaGuide />}
      title={t("schedules.screen.title")}
      subtitle={t("schedules.screen.subtitle")}
      actions={(
        <Button onClick={() => runAction("schedules.new")} className={PRIMARY}>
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
        <>
          <SchedulesSummary schedules={list} />
          <WeekAgenda schedules={list} />
          {groups.map(({ group, schedules: items }) => (
            <section key={group} aria-labelledby={`schedules-${group}`} className="flex flex-col gap-2">
              <h2 id={`schedules-${group}`} className="text-muted-fg flex items-center gap-2 text-xs font-semibold tracking-wide uppercase">
                {group === "bot" ? <BotIcon aria-hidden className="size-3.5" /> : <SquareTerminalIcon aria-hidden className="size-3.5" />}
                {t(`schedules.group.${group}`)}
                <span className="font-normal tabular-nums">{count(items.length)}</span>
              </h2>
              <ul aria-label={t(`schedules.group.${group}`)} className="border-line divide-line flex flex-col divide-y rounded-lg border">
                {items.map((schedule) => <ScheduleRow key={schedule.id} schedule={schedule} />)}
              </ul>
            </section>
          ))}
        </>
      )}
    </AreaPage>
  );
}

/** "Próximos 7 dias": cada dia com os agendamentos que rodam nele e as horas. Mais de quatro vezes no dia vira contagem. */
function WeekAgenda({ schedules }: { schedules: readonly Schedule[] }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const agenda = useScheduleAgenda(AGENDA_DAYS);
  const byId = new Map(schedules.map((s) => [s.id, s]));
  const days = agenda.data ? agendaDays(agenda.data, now) : [];
  const dayLabel = (day: AgendaDay) =>
    day.offset === 0 ? t("agenda.week.today") : day.offset === 1 ? t("agenda.week.tomorrow") : weekdayDay(day.items[0]!.times[0]!);
  return (
    <section aria-labelledby="agenda-week" className="flex flex-col gap-2">
      <h2 id="agenda-week" className="text-muted-fg flex items-center gap-2 text-xs font-semibold tracking-wide uppercase">
        <CalendarDaysIcon aria-hidden className="size-3.5" /> {t("agenda.week.title")}
      </h2>
      {agenda.isError ? (
        <p role="alert" className="text-failed text-sm">{t("agenda.week.error", { message: agenda.error.message })}</p>
      ) : agenda.isSuccess && days.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("agenda.week.empty")}</p>
      ) : (
        <ol aria-label={t("agenda.week.title")} className="grid gap-2 [grid-template-columns:repeat(auto-fill,minmax(12rem,1fr))]">
          {days.map((day) => (
            <li key={day.day} aria-label={dayLabel(day)} className="border-line flex flex-col gap-1.5 rounded-lg border p-3">
              <span className={cx("text-xs font-semibold capitalize", day.offset === 0 && "text-primary")}>{dayLabel(day)}</span>
              <ul className="flex flex-col gap-1">
                {day.items.map((item) => {
                  const schedule = byId.get(item.scheduleId);
                  const many = item.times.length > 4;
                  return (
                    <li key={item.scheduleId} className="flex items-baseline justify-between gap-2 text-sm">
                      <span className="truncate">{schedule?.name ?? item.scheduleId}</span>
                      <span className="text-muted-fg shrink-0 text-xs tabular-nums" title={item.times.map(shortTime).join(", ")}>
                        {many ? t("agenda.week.every", { count: item.times.length }) : item.times.map(shortTime).join(" · ")}
                      </span>
                    </li>
                  );
                })}
              </ul>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

/** Os ligados primeiro, pela próxima execução; os desligados no fim. */
const sortKey = (schedule: Schedule) => {
  const next = nextRunOf(schedule);
  return next ? Date.parse(next) : Number.MAX_SAFE_INTEGER;
};

/** "3 ligados · próxima: Relatório, em 20 min", no alto da lista. */
function SchedulesSummary({ schedules }: { schedules: readonly Schedule[] }) {
  const { t } = useTranslation();
  const now = useNow(30_000);
  const { enabled, next } = schedulesOverview(schedules);
  const at = next ? nextRunOf(next) : null;
  return (
    <p className="text-muted-fg flex flex-wrap items-center gap-x-2 text-sm">
      <span>{enabled === 0 ? t("schedules.summary.none") : t("schedules.summary.enabled", { count: enabled })}</span>
      {next && at && (
        <>
          <span aria-hidden>·</span>
          <span title={dateTime(at)}>{t("schedules.summary.next", { name: next.name, when: fromNow(at, now) })}</span>
        </>
      )}
    </p>
  );
}

function ScheduleRow({ schedule }: { schedule: Schedule }) {
  const { t } = useTranslation();
  const now = useNow(30_000);
  const save = useSaveSchedule();
  const run = useRunScheduleNow();
  const next = nextRunOf(schedule);
  const gone = useTargetGone(schedule);
  const [history, setHistory] = useState(false);
  const toggle = (enabled: boolean) => save.mutate({ id: schedule.id, input: { ...scheduleInputOf(schedule), enabled } });
  const edit = () => runAction("schedules.new", { scheduleId: schedule.id });
  const [deleting, setDeleting] = useState(false);
  const runNowActionProps = runNowAction.bind(() => run.mutate(schedule.id), { disabled: run.isPending });
  const editActionProps = editAction.bind(edit);
  return (
    <RowMenu items={<>
      <MenuItem {...runNowActionProps.item}>{t("schedules.row.runNow")}</MenuItem>
      <MenuItem {...titleAction.item(() => setHistory(!history))}>{t("schedules.history.title")}</MenuItem>
      <MenuItem {...editActionProps.item}>{t("schedules.row.edit", { name: schedule.name })}</MenuItem>
      <MenuItem {...toggleAction.item(() => toggle(!schedule.enabled), { disabled: save.isPending })}>{t(schedule.enabled ? "contextMenu.disable" : "contextMenu.enable")}</MenuItem>
      <MenuItem className="text-failed" {...deleteAction.item(() => setDeleting(true))}>{t("schedules.row.delete", { name: schedule.name })}</MenuItem>
    </>}><li aria-label={schedule.name} className={cx("flex flex-wrap items-start gap-x-4 gap-y-2 px-4 py-3", !schedule.enabled && "opacity-70")}>
      <Collapsible open={history} onOpenChange={setHistory} className="contents">
      <Switch
        aria-label={t("schedules.row.toggle", { name: schedule.name })}
        checked={schedule.enabled}
        disabled={save.isPending}
        onCheckedChange={toggle}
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
          {schedule.last_task && schedule.last_status && <LastTask id={schedule.last_task} status={schedule.last_status} />}
        </dd>
      </dl>
      <div className="flex items-center gap-1">
        <CollapsibleTrigger aria-label={t("schedules.history.toggle", { name: schedule.name })} className="group text-muted-fg hover:text-fg h-8 gap-1 px-2 text-xs">
          <HistoryIcon aria-hidden className="size-4" /> <span>{t("schedules.history.title")}</span>
          <ChevronDownIcon aria-hidden className="size-3.5 transition-transform group-aria-expanded:rotate-180 motion-reduce:transition-none" />
        </CollapsibleTrigger>
        <Button {...runNowActionProps.button}>
          <PlayIcon aria-hidden className="size-4" /> <span>{t("schedules.row.runNow")}</span>
        </Button>
        <Button aria-label={t("schedules.row.edit", { name: schedule.name })} title={t("schedules.row.edit", { name: schedule.name })}
          {...editActionProps.button}>
          <PencilIcon aria-hidden className="size-4" />
        </Button>
        <DeleteSchedule open={deleting} setOpen={setDeleting} schedule={schedule} />
      </div>
      {schedule.last_error && <p className="text-failed basis-full text-xs break-words">{schedule.last_error}</p>}
      {gone && !schedule.enabled && <p className="basis-full text-xs">{t("schedules.row.targetGone")}</p>}
      {save.error && <p role="alert" className="text-failed basis-full text-xs">{save.error.message}</p>}
      {run.error && <p role="alert" className="text-failed basis-full text-xs">{run.error.message}</p>}
      <CollapsiblePanel className="basis-full">
        <ScheduleHistory schedule={schedule} />
      </CollapsiblePanel>
      </Collapsible>
    </li></RowMenu>
  );
}

/** As últimas execuções do agendamento, das mais novas; só busca com o histórico aberto (o painel monta aí). */
function ScheduleHistory({ schedule }: { schedule: Schedule }) {
  const { t } = useTranslation();
  const runs = useScheduleRuns(schedule.id, true, HISTORY_LIMIT);
  const list = runs.data ?? [];
  if (runs.isError) return <p role="alert" className="text-failed text-xs">{runs.error.message}</p>;
  if (runs.isPending) return <p role="status" className="av-shimmer text-muted-fg text-xs">{t("docbot.loading")}</p>;
  if (list.length === 0) return <p className="text-muted-fg text-xs">{t("schedules.history.empty")}</p>;
  return (
    <ul aria-label={t("schedules.history.list", { name: schedule.name })} className="bg-muted/40 divide-line flex flex-col divide-y rounded-lg">
      {list.map((task) => <RunRow key={task.id} task={task} showSource={false} />)}
    </ul>
  );
}

/**
 * O bot ou o projeto do alvo não existe mais (o daemon desliga o agendamento na hora). Só depois de a lista carregar:
 * enquanto carrega, não é palpite.
 */
function useTargetGone(schedule: Pick<Schedule, "target">) {
  const { target } = schedule;
  const bots = useBots(target.kind === "bot").data;
  const projects = useProjects().data;
  if (target.kind === "bot") return !!bots && !bots.some((b) => b.id === target.bot_id);
  return !!projects && !projects.some((p) => p.id === target.project_id);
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
    // Enquanto a lista carrega, um rótulo neutro: "não encontrado" só depois de saber.
    const name = bot?.name ?? (bots ? t("schedules.row.missingBot") : t("botOrigin.unknownBot"));
    return (
      <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-1.5 text-xs">
        <EntityAvatar avatar={bot?.avatar} name={name} size="xs" />
        {bot ? <Link to="/bots/$botId" params={{ botId: bot.id }} className="hover:text-primary font-medium">{name}</Link> : <span>{name}</span>}
        {prompt && <span className="min-w-0 truncate" title={prompt}>· {prompt}</span>}
      </span>
    );
  }
  const project = projectName(projects, target.project_id);
  const preset = target.preset_id ? presets?.find((p) => p.id === target.preset_id) : undefined;
  // O preset apagado roda com o agent padrão do projeto; o aviso diz que o escolhido sumiu.
  const agent = target.preset_id === null
    ? <span>· {t("schedules.row.defaultAgent")}</span>
    : preset
      ? <span>· {preset.name}</span>
      : presets && <span>· <span className="text-cancelled">{t("schedules.row.missingPreset")}</span></span>;
  return (
    <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-1.5 text-xs">
      <ProjectIcon name={project} className="size-3.5" /> <span className="font-medium">{project}</span>
      {agent}
      {prompt && <span className="min-w-0 truncate" title={prompt}>· {prompt}</span>}
    </span>
  );
}

/** O estado da última execução, que o daemon manda com o agendamento (`last_status`), com link para a tarefa. */
function LastTask({ id, status }: { id: string; status: TaskStatus }) {
  const { t } = useTranslation();
  return (
    <Link to="/tasks/$taskId" params={{ taskId: id }} className="no-underline" aria-label={t("schedules.row.openLast")}>
      <StatusBadge status={status} />
    </Link>
  );
}

function DeleteSchedule({ open, setOpen, schedule }: { open: boolean; setOpen: (open: boolean) => void; schedule: Schedule }) {
  const { t } = useTranslation();
  const remove = useDeleteSchedule();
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
          <Button className="text-failed"
            {...confirmAction.button(() => void remove.mutateAsync(schedule.id).then(() => setOpen(false), () => undefined), { disabled: remove.isPending, confirm: t("schedules.delete.title", { name: schedule.name }) })}>
            {t("schedules.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
