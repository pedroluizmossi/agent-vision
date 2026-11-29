import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { ActivityIcon, MinusIcon } from "lucide-react";
import { AGENT_LABEL, type Task } from "@/api";
import type { BoardFilter } from "@/lib/board";
import { cx } from "@/lib/cx";
import { useBoardColumn } from "@/lib/daemon";
import { basename } from "@/lib/format";
import { isRunning, useJobs } from "@/lib/jobs";
import { SERVICE_DOT, hasProcess, useServices } from "@/lib/services";
import { taskName } from "@/lib/task-name";
import { terminalsQuery } from "@/lib/terminals";
import { toolWindows } from "@/lib/tool-windows";
import { JobItem } from "./JobItem";
import { StatusBadge } from "./StatusBadge";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";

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
  const running = useBoardColumn(ALL_TASKS, "running", 50).data ?? [];
  const queued = useBoardColumn(ALL_TASKS, "queued", 50).data ?? [];
  const services = (useServices().data ?? []).filter((service) => hasProcess(service.status));
  const terminals = (useQuery(terminalsQuery).data ?? []).filter((terminal) => terminal.exit_code === null);
  const active = jobs.filter(isRunning);
  const recent = jobs.filter((job) => !isRunning(job)).slice(0, RECENT);
  const empty = jobs.length + running.length + queued.length + services.length + terminals.length === 0;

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
        {empty && <p className="text-muted-fg px-3 py-4 text-sm">{t("activity.empty")}</p>}
        <Group id="activity-jobs" title={t("activity.jobs")} count={active.length} hidden={active.length === 0}>
          {active.map((job) => <JobItem key={job.id} job={job} />)}
        </Group>
        <Group id="activity-tasks" title={t("activity.tasks")} count={running.length + queued.length} hidden={running.length + queued.length === 0}>
          {[...running, ...queued].map((task) => <TaskRow key={task.id} task={task} />)}
        </Group>
        <Group id="activity-services" title={t("activity.services")} count={services.length} hidden={services.length === 0}>
          {services.map((service) => (
            <li key={service.id}>
              <button type="button" onClick={() => toolWindows.show("services", { focus: true })}
                className={cx(ROW, "hover:bg-muted/60 w-full cursor-pointer text-start")}>
                <span className="flex min-w-0 items-center gap-2 text-sm">
                  <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
                  <span className="min-w-0 flex-1 truncate">{service.name}</span>
                  <span className="text-muted-fg shrink-0 text-xs">{t(`services.status.${service.status}`)}</span>
                </span>
              </button>
            </li>
          ))}
        </Group>
        <Group id="activity-terminals" title={t("activity.terminals")} count={terminals.length} hidden={terminals.length === 0}>
          {terminals.map((terminal) => (
            <li key={terminal.id}>
              <Link to="/terminals/$terminalId" params={{ terminalId: terminal.id }} search={(s) => s}
                className={cx(ROW, "hover:bg-muted/60")}>
                <span className="truncate text-sm">
                  {terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle")}
                </span>
                <span className="text-muted-fg truncate text-xs">{basename(terminal.cwd)}</span>
              </Link>
            </li>
          ))}
        </Group>
        <Group id="activity-recent" title={t("activity.recent")} count={recent.length} hidden={recent.length === 0}>
          {recent.map((job) => <JobItem key={job.id} job={job} />)}
        </Group>
      </div>
    </section>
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
      <Link to="/tasks/$taskId" params={{ taskId: task.id }} search={(s) => s} className={cx(ROW, "hover:bg-muted/60")}>
        <span className="truncate text-sm">{taskName(task)}</span>
        <span className="text-muted-fg flex items-center gap-2 text-xs">
          <StatusBadge status={task.status} />
          <span>{AGENT_LABEL[task.agent]}</span>
        </span>
      </Link>
    </li>
  );
}
