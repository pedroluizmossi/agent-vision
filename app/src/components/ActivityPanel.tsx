import { useScope } from "@/lib/workspaces";
import { projectOf } from "@/lib/projects";
import { TaskMenu } from "@/components/menus/TaskMenu";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { ActivityIcon, MinusIcon } from "lucide-react";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, type Task, type WorkItemMention } from "@/api";
import type { BoardFilter } from "@/lib/board";
import { cx } from "@/lib/cx";
import { upcomingSchedules } from "@/lib/bots-home";
import { useBoardColumn, useBots, usePresets, useProjects, useSchedules } from "@/lib/daemon";
import { basename, relative } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { isRunning, useJobs } from "@/lib/jobs";
import { SERVICE_DOT, hasProcess, selectService, useServices } from "@/lib/services";
import { taskName } from "@/lib/task-name";
import { terminalsQuery } from "@/lib/terminals";
import { toolWindows } from "@/lib/tool-windows";
import { useProviders } from "@/lib/providers";
import { itemNumber } from "@/lib/work-item-sources";
import { selectWorkItem } from "@/lib/work-items";
import { unseenMention, useWorkWatch } from "@/lib/work-watch";
import { useNow } from "@/hooks/use-now";
import { conversationRoute } from "@/lib/chats";
import { useUserSettings } from "@/lib/settings-context";
import { ActivityCounts } from "./ActivityButton";
import { JobItem } from "./JobItem";
import { UpcomingSchedule } from "./bots/BotsHome";
import { StatusBadge } from "./StatusBadge";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";
import { WorkItemKind } from "./work-items/WorkItemKind";
import { AgentFace, ChatMark, TaskCli, TaskMark } from "./TaskFace";
import { PlainButton } from "@/components/PlainButton";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";
const ROW = "flex min-w-0 flex-col gap-1 px-3 py-2";
const RECENT = 10;
const ALL_TASKS: BoardFilter = { period: "all" };

/**
 * A janela Atividade (decisão 0017): o que roda em segundo plano, cada parte lida da própria consulta.
 * Jobs, tarefas, serviços e terminais seguem donos dos seus dados; a janela só junta.
 */
export function ActivityPanel() {
  const { t } = useTranslation();
  const jobs = useJobs().data ?? [];
  const scope = useScope();
  const projects = useProjects().data ?? [];
  const { countChats } = useUserSettings();
  const filter = { ...ALL_TASKS, project: scope.param, chats: countChats };
  const running = useBoardColumn(filter, "running", 50).data ?? [];
  const queued = useBoardColumn(filter, "queued", 50).data ?? [];
  const services = (useServices().data ?? []).filter((service) => scope.includes(service.project_id) && hasProcess(service.status));
  const terminals = (useQuery(terminalsQuery).data ?? []).filter((terminal) => scope.includes(projectOf(terminal.cwd, projects)?.id) && terminal.exit_code === null);
  const active = jobs.filter(isRunning);
  const recent = jobs.filter((job) => !isRunning(job)).slice(0, RECENT);
  const watch = useWorkWatch().data;
  const mentions = (watch?.mentions ?? []).filter(m => !scope.param || m.projects.some(id => scope.includes(id)));
  const now = useNow(60_000);
  // Os agendamentos também aparecem aqui: sem eles na conta, "nada rodando" vinha junto com a lista deles.
  const schedules = upcomingSchedules(useSchedules().data ?? [], Number.POSITIVE_INFINITY).length;
  const empty = jobs.length + running.length + queued.length + services.length + terminals.length + mentions.length + schedules === 0;

  return (
    <section aria-label={t("activity.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <header className="border-line flex min-w-0 items-center gap-1 border-b px-2 py-1">
        <ActivityIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <h2 className="truncate px-1 text-sm font-medium">{t("activity.title")}</h2>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <ToolWindowMenu id="activity" />
          <Button aria-label={t("activity.hide")} title={t("activity.hide")} onClick={() => toolWindows.hide("activity")} className={ghost}>
            <MinusIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="border-line flex flex-col gap-1 border-b px-1 py-2"><ActivityCounts /></div>
        {empty && <p className="text-muted-fg px-3 py-4 text-sm">{t("activity.empty")}</p>}
        <Group id="activity-jobs" title={t("activity.jobs")} count={active.length} hidden={active.length === 0}>
          {active.map((job) => <JobItem key={job.id} job={job} />)}
        </Group>
        <Group id="activity-tasks" title={t("activity.tasks")} count={running.length + queued.length} hidden={running.length + queued.length === 0}>
          {[...running, ...queued].map((task) => <TaskRow key={task.id} task={task} />)}
        </Group>
        <UpcomingSchedules />
        <Group id="activity-services" title={t("activity.services")} count={services.length} hidden={services.length === 0}>
          {services.map((service) => (
            <li key={service.id}>
              <PlainButton onClick={() => { selectService(service.id); toolWindows.show("services", { focus: true }); }}
                className={cx(ROW, "hover:bg-muted/60 w-full cursor-pointer text-start")}>
                <span className="flex min-w-0 items-center gap-2 text-sm">
                  <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
                  <span className="min-w-0 flex-1 truncate">{service.name}</span>
                  <span className="text-muted-fg shrink-0 text-xs">{t(`services.status.${service.status}`)}</span>
                </span>
              </PlainButton>
            </li>
          ))}
        </Group>
        <Group id="activity-terminals" title={t("activity.terminals")} count={terminals.length} hidden={terminals.length === 0}>
          {terminals.map((terminal) => (
            <li key={terminal.id}>
              <Link to="/terminals/$terminalId" params={{ terminalId: terminal.id }} search={(s) => s}
                className={cx(ROW, "hover:bg-muted/60")}>
                <span className="flex min-w-0 items-center gap-1.5 truncate text-sm">
                  {terminal.agent && <AgentFace agent={terminal.agent} size="xs" />}
                  <span className="truncate">{terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle")}</span>
                </span>
                <span className="text-muted-fg truncate text-xs">{basename(terminal.cwd)}</span>
              </Link>
            </li>
          ))}
        </Group>
        <Group id="activity-mentions" title={t("activity.mentions")} count={mentions.length} hidden={mentions.length === 0}>
          {mentions.map((mention) => (
            <MentionRow key={`${mention.provider}:${mention.id}`} mention={mention} now={now}
              fresh={unseenMention(watch, mention.provider, mention.id)} />
          ))}
        </Group>
        <Group id="activity-recent" title={t("activity.recent")} count={recent.length} hidden={recent.length === 0}>
          {recent.map((job) => <JobItem key={job.id} job={job} />)}
        </Group>
      </div>
    </section>
  );
}

/** Os próximos agendamentos ligados; some sem nenhum (e com o daemon sem agendamentos). */
function UpcomingSchedules() {
  const { t } = useTranslation();
  const schedules = useSchedules().data ?? [];
  // O cabeçalho conta todos os ligados com próxima data, como nos outros grupos; a lista mostra os primeiros.
  const total = upcomingSchedules(schedules, Number.POSITIVE_INFINITY).length;
  const upcoming = upcomingSchedules(schedules);
  const bots = useBots(upcoming.some((schedule) => schedule.target.kind === "bot")).data;
  const projects = useProjects().data;
  const presets = usePresets().data;
  const now = useNow(30_000);
  const byId = bots ? new Map(bots.map((bot) => [bot.id, bot])) : undefined;
  return (
    <Group id="activity-schedules" title={t("activity.schedules")} count={total} hidden={total === 0}>
      {upcoming.map((schedule) => (
        <li key={schedule.id} aria-label={schedule.name} className="hover:bg-muted/60 relative flex min-w-0 items-center gap-2 px-3 py-2">
          <UpcomingSchedule schedule={schedule} bots={byId} projects={projects} presets={presets} now={now} compact />
        </li>
      ))}
    </Group>
  );
}

function Group({ id, title, count, hidden, children }: { id: string; title: string; count: number; hidden: boolean; children: ReactNode }) {
  if (hidden) return null;
  return (
    <section aria-labelledby={id} className="border-line border-b last:border-b-0">
      <h3 id={id} className="text-muted-fg flex items-center gap-2 px-3 pt-3 pb-1 text-xs font-medium uppercase">
        {title} <span className="tabular-nums">{count}</span>
      </h3>
      <ul className="pb-1">{children}</ul>
    </section>
  );
}

function TaskRow({ task }: { task: Task }) {
  return (
    <li>
      <TaskMenu task={task}><Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} className={cx(ROW, "hover:bg-muted/60")}>
        <span className="flex min-w-0 items-center gap-1.5 text-sm"><ChatMark task={task} /><span className="truncate">{taskName(task)}</span></span>
        <span className="text-muted-fg flex items-center gap-2 text-xs">
          <StatusBadge status={task.status} />
          <TaskMark task={task} metadata />
          <TaskCli task={task} variant="plain" />
        </span>
      </Link></TaskMenu>
    </li>
  );
}

/** Uma menção: abre o item na janela Work Items, ou no navegador quando nenhum projeto vê o board. */
function MentionRow({ mention, now, fresh }: { mention: WorkItemMention; now: number; fresh: boolean }) {
  const { t } = useTranslation();
  // O número segue a fonte (`#12` ou `PROJ-12`), que só se conhece com os provedores lidos.
  useProviders();
  const projectId = mention.projects[0];
  const open = () => {
    if (projectId) {
      selectWorkItem({ projectId, provider: mention.provider, id: mention.id });
      toolWindows.show("workItems", { focus: true });
    } else {
      openExternal(mention.url).catch((e: Error) => toast.error(t("workItems.openError"), { description: e.message }));
    }
  };
  return (
    <li>
      <PlainButton onClick={open} className={cx(ROW, "hover:bg-muted/60 w-full cursor-pointer text-start")}>
        <span className="flex min-w-0 items-center gap-2 text-sm">
          <WorkItemKind kind={mention.kind} />
          {fresh && (
            <span data-fresh className="bg-primary size-2 shrink-0 rounded-pill">
              <span className="sr-only">{t("workWatch.fresh")}</span>
            </span>
          )}
          <span className="min-w-0 flex-1 truncate">
            <span className="text-muted-fg tabular-nums">{itemNumber(mention.provider, mention.id)}</span> {mention.title}
          </span>
        </span>
        <span className="text-muted-fg flex gap-2 text-xs">
          {mention.state && <span>{mention.state}</span>}
          {mention.updated_at && <span>{relative(mention.updated_at, now)}</span>}
        </span>
      </PlainButton>
    </li>
  );
}
