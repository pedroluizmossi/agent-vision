// Os bots onde o usuário já olha (ADR 0034): o bloco "Bots e agendamentos" da visão geral e a linha de um próximo
// agendamento, que a janela Atividade também usa. As execuções saem das tarefas já em cache (`bot.id` na `meta`) e
// do resumo dos bots; nada aqui consulta o daemon por item.
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { BotMessageSquareIcon, CalendarPlusIcon, PlusIcon } from "lucide-react";
import type { Bot, Preset, Project, Schedule, Task } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { ProjectIcon } from "@/components/ProjectIcon";
import { StatusBadge } from "@/components/StatusBadge";
import { botIdOf } from "@/lib/bot-origin";
import { botRuns, upcomingSchedules } from "@/lib/bots-home";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useBotSummaries, usePresets, useProjects, useSchedules } from "@/lib/daemon";
import { projectName } from "@/lib/bot-links";
import { dateTime, fromNow, relative } from "@/lib/format";
import { recurrenceText } from "@/lib/schedules";
import { taskName } from "@/lib/task-name";
import { useNow } from "@/hooks/use-now";

const SMALL = "h-7 px-2 text-xs";
const EMPTY = "text-muted-fg border-line mt-1.5 rounded-lg border border-dashed px-3 py-3 text-sm";

/** O bloco da visão geral: próximos agendamentos, execuções de bot rodando e as últimas, e os atalhos. */
export function BotsHomeBlock({ tasks }: { tasks: readonly Task[] }) {
  const { t } = useTranslation();
  const summaries = useBotSummaries();
  const schedules = useSchedules();
  const projects = useProjects().data;
  const presets = usePresets().data;
  const now = useNow(30_000);
  const bots = (summaries.data ?? []).map((summary) => summary.bot);
  const byId = new Map(bots.map((bot) => [bot.id, bot]));
  // O resumo conta todas as execuções rodando; o cache das tarefas pode ter só as mais recentes.
  const running = (summaries.data ?? []).reduce((sum, summary) => sum + (summary.running ?? 0), 0);
  const upcoming = upcomingSchedules(schedules.data ?? []);
  const runs = botRuns(tasks);
  // Só com os dois: com um só, "nenhum bot" ou "bot removido" seriam palpite.
  const loaded = summaries.data !== undefined && schedules.data !== undefined;
  const empty = loaded && bots.length === 0 && (schedules.data ?? []).length === 0;

  return (
    <section aria-label={t("home.bots")} className="min-w-0">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-baseline gap-2 text-sm font-semibold">
          {t("home.bots")}
          {running > 0 && <span className="text-running font-normal tabular-nums">{t("home.bots.running", { count: running })}</span>}
        </h2>
        {loaded && !empty && (
          <div className="flex flex-wrap items-center gap-1">
            {bots.length > 0 && (
              <Button className={SMALL} onClick={() => runAction("bots.run")}>
                <BotMessageSquareIcon aria-hidden className="size-3.5" /> {t("home.bots.ask")}
              </Button>
            )}
            <Button className={SMALL} onClick={() => runAction("schedules.new")}>
              <CalendarPlusIcon aria-hidden className="size-3.5" /> {t("home.bots.newSchedule")}
            </Button>
          </div>
        )}
      </div>
      {summaries.isLoadingError || schedules.isLoadingError ? (
        <p role="alert" className="text-failed mt-2 text-sm">{t("home.bots.error")}</p>
      ) : !loaded ? (
        <p role="status" className="av-shimmer text-muted-fg mt-2 text-sm">{t("home.bots.loading")}</p>
      ) : empty ? (
        <div className={cx(EMPTY, "mt-2 flex flex-col items-start gap-2")}>
          <p>{t("home.bots.empty")}</p>
          <Button className={SMALL} onClick={() => runAction("bots.new")}>
            <PlusIcon aria-hidden className="size-3.5" /> {t("home.bots.newBot")}
          </Button>
        </div>
      ) : (
        <>
          <h3 className="text-muted-fg mt-3 text-xs font-medium">{t("home.bots.upcoming")}</h3>
          {upcoming.length === 0 ? (
            <p className={EMPTY}>{t("home.bots.upcomingEmpty")}</p>
          ) : (
            <ul aria-label={t("home.bots.upcoming")} className="mt-1.5 flex flex-col gap-1.5">
              {upcoming.map((schedule) => (
                <li key={schedule.id} aria-label={schedule.name} className="border-line hover:bg-muted relative flex items-center gap-3 rounded-lg border px-3 py-2">
                  <UpcomingSchedule schedule={schedule} bots={summaries.data ? byId : undefined} projects={projects} presets={presets} now={now} />
                </li>
              ))}
            </ul>
          )}
          <h3 className="text-muted-fg mt-3 text-xs font-medium">{t("home.bots.runs")}</h3>
          {runs.running.length + runs.finished.length === 0 ? (
            <p className={EMPTY}>{t("home.bots.runsEmpty")}</p>
          ) : (
            <ul aria-label={t("home.bots.runs")} className="mt-1.5 flex flex-col gap-1.5">
              {[...runs.running, ...runs.finished].map((task) => (
                <BotRunRow key={task.id} task={task} bot={byId.get(botIdOf(task) ?? "")} now={now} />
              ))}
            </ul>
          )}
        </>
      )}
    </section>
  );
}

/** Uma execução de bot: o rosto do bot, o título com link para a tarefa, o estado ao vivo e quando. */
function BotRunRow({ task, bot, now }: { task: Task; bot: Bot | undefined; now: number }) {
  const { t } = useTranslation();
  const name = bot?.name ?? task.meta?.["bot.name"] ?? t("home.bots.missingBot");
  const title = taskName(task);
  const at = task.finished_at ?? task.started_at ?? task.created_at;
  return (
    <li aria-label={title} className="border-line hover:bg-muted relative flex items-center gap-3 rounded-lg border px-3 py-2">
      <EntityAvatar avatar={bot?.avatar} name={name} size="sm" />
      <div className="min-w-0 flex-1">
        <Link to="/tasks/$taskId" params={{ taskId: task.id }} search={(s) => s} title={title}
          className="block truncate text-sm font-medium no-underline after:absolute after:inset-0">
          {title}
        </Link>
        <p className="text-muted-fg mt-0.5 flex min-w-0 items-center gap-2 text-xs">
          <span className="min-w-0 truncate">{name}</span>
          <StatusBadge status={task.status} className="shrink-0" />
          <span className="ms-auto shrink-0 tabular-nums" title={dateTime(at)}>{relative(at, now)}</span>
        </p>
      </div>
    </li>
  );
}

/**
 * O conteúdo de um próximo agendamento: o rosto do alvo (o bot, o preset ou a pasta do projeto), o nome com link
 * para Agendamentos, a recorrência em frase com o alvo, e quanto falta. Quem chama dá o `<li>`.
 */
export function UpcomingSchedule({
  schedule,
  bots,
  projects,
  presets,
  now,
  compact = false,
}: {
  schedule: Schedule;
  /** `undefined` enquanto a lista de bots carrega (a linha não diz "Bot removido" antes de saber). */
  bots: ReadonlyMap<string, Pick<Bot, "name" | "avatar">> | undefined;
  projects: readonly Project[] | undefined;
  /** `undefined` enquanto os presets carregam (idem para "preset removido"). */
  presets: readonly Preset[] | undefined;
  now: number;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const target = scheduleTarget(t, schedule, bots, projects, presets);
  const at = schedule.next_run;
  return (
    <>
      {target.face === "project" ? (
        <ProjectIcon name={target.name} className={compact ? "size-4" : "size-5"} />
      ) : (
        <EntityAvatar avatar={target.avatar} name={target.name} size={compact ? "xs" : "sm"} />
      )}
      <div className="min-w-0 flex-1">
        <Link to="/schedules" search={(s) => s} title={schedule.name}
          className="block truncate text-sm font-medium no-underline after:absolute after:inset-0">
          {schedule.name}
        </Link>
        <p className="text-muted-fg truncate text-xs">
          {recurrenceText(t, schedule.recurrence)} · {target.label}
          {target.warning && <> · <span className="text-cancelled">{target.warning}</span></>}
        </p>
      </div>
      {at && <span className="text-muted-fg shrink-0 text-xs tabular-nums" title={dateTime(at)}>{fromNow(at, now)}</span>}
    </>
  );
}

/** `name` dá a arte padrão do rosto; `label` é o que a linha escreve; `warning`, o alvo que sumiu. */
type Target = { warning?: string } & (
  | { face: "avatar"; name: string; label: string; avatar: Bot["avatar"] | undefined }
  | { face: "project"; name: string; label: string }
);

function scheduleTarget(
  t: TFunction,
  schedule: Schedule,
  bots: ReadonlyMap<string, Pick<Bot, "name" | "avatar">> | undefined,
  projects: readonly Project[] | undefined,
  presets: readonly Preset[] | undefined,
): Target {
  const { target } = schedule;
  if (target.kind === "bot") {
    const bot = bots?.get(target.bot_id);
    const name = bot?.name ?? (bots ? t("home.bots.missingBot") : t("botOrigin.unknownBot"));
    return { face: "avatar", name, label: name, avatar: bot?.avatar };
  }
  const project = projectName(projects, target.project_id);
  if (target.kind === "workflow") return { face: "project", name: project, label: `${target.workflow} · ${project}` };
  const preset = target.preset_id ? presets?.find((p) => p.id === target.preset_id) : undefined;
  if (preset) return { face: "avatar", name: preset.name, label: `${preset.name} · ${project}`, avatar: preset.avatar };
  // Preset que não está na lista carregada: o daemon roda com o agent padrão do projeto (e tira o preset).
  const gone = target.preset_id !== null && presets !== undefined;
  return { face: "project", name: project, label: project, ...(gone ? { warning: t("schedules.row.missingPreset") } : {}) };
}
