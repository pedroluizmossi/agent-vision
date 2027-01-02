import { memo, useCallback, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { MonitorIcon } from "lucide-react";
import { isSettled, type RemoteTask } from "@/api";
import { useRemoteTasks } from "@/lib/daemon";
import { remoteTasksQuery } from "@/lib/daemon/remote";
import { remoteAgent, remoteState, taskOf } from "@/lib/remote-tasks";
import { taskHeading, taskName } from "@/lib/task-name";
import { useFlip } from "@/lib/use-flip";
import { useUserSettings } from "@/lib/settings-context";
import { DeletionPending, RemoteStatus } from "@/components/remote/RemoteStatus";
import { SidebarRow } from "@/components/SidebarRow";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { FILTERS, type Filter } from "@/router-search";
import { applyFilter, type TaskListFilter } from "./filters";
import { Section, ShowMore, SidebarDate, useLimited } from "./sidebar-parts";

/** A que a máquina deixou de mostrar guarda o último estado, e não é uma ativa. */
const shownIn = (remote: RemoteTask, filter: Filter, extra: TaskListFilter) =>
  !(filter === "active" && remoteState(remote) === "withheld") && applyFilter([taskOf(remote)], filter, extra).length > 0;

/** Quantas cada filtro mostra aqui, para somar ao total dele. A barra só redesenha quando um número muda. */
export function useRemoteCounts(extra: TaskListFilter) {
  const select = useCallback((remotes: RemoteTask[]) =>
    Object.fromEntries(FILTERS.map((filter) => [filter, remotes.filter((remote) => shownIn(remote, filter, extra)).length])) as Record<Filter, number>, [extra]);
  return useQuery({ ...remoteTasksQuery, select }).data;
}

/** As tarefas das outras máquinas, num grupo por máquina. Sem nenhuma, nada aparece. */
export function RemoteItems({ extra }: { extra: TaskListFilter }) {
  const remotes = useRemoteTasks().data;
  const filter = useSearch({ from: "__root__", select: (s) => s.filter }) ?? "all";
  const machines = useMemo(() => {
    const shown = new Map<string, RemoteTask[]>();
    for (const remote of remotes ?? []) {
      if (!shownIn(remote, filter, extra)) continue;
      const list = shown.get(remote.machine_id);
      if (list) list.push(remote);
      else shown.set(remote.machine_id, [remote]);
    }
    return [...shown];
  }, [remotes, filter, extra]);
  return machines.map(([id, tasks]) => <MachineGroup key={id} id={id} tasks={tasks} />);
}

function MachineGroup({ id, tasks }: { id: string; tasks: RemoteTask[] }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const flip = useFlip<HTMLDivElement>({ enter: false });
  const current = useParams({ strict: false, select: ({ remoteId }) => (tasks.some((remote) => remote.id === remoteId) ? remoteId : undefined) });
  const selected = tasks.findIndex((remote) => remote.id === current);
  const page = useLimited(tasks, selected);
  const name = tasks[0]!.machine_name;
  return (
    <section aria-label={t("remote.machineTasks", { machine: name })} className="border-line mt-1 border-t pt-1.5">
      <h3 className="flex min-w-0 items-center gap-1.5 px-1 py-0.5 text-sm font-medium">
        <MonitorIcon aria-hidden className="text-muted-fg size-4 shrink-0" /><span className="truncate" title={name}>{name}</span>
      </h3>
      <Section title={t("sidebar.taskCount", { count: tasks.length })} stateKey={`machine:${id}`} reveal={selected >= 0}>
        <Listbox ref={flip} aria-label={t("remote.machineTasks", { machine: name })} className="task-list" value={current ?? null}
          onValueChange={(remoteId) => {
            if (typeof remoteId === "string") void navigate({ to: "/machines/$machineId/tasks/$remoteId", params: { machineId: id, remoteId }, search: (s) => s });
          }}>
          {page.visible.map((remote) => <RemoteOption key={remote.id} remote={remote} />)}
        </Listbox>
        <ShowMore {...page} />
      </Section>
    </section>
  );
}

const RemoteOption = memo(function RemoteOption({ remote }: { remote: RemoteTask }) {
  useUserSettings();
  const task = taskOf(remote);
  const agent = remoteAgent(remote);
  return (
    <ListboxItem value={remote.id} label={taskName(task)} title={taskHeading(task)} data-flip-id={remote.id} data-settled={isSettled(task.status) ? "true" : undefined}
      className="av-enter av-sidebar-row group flex w-full min-w-0 flex-col rounded-md text-left">
      <SidebarRow
        mark={agent ? <TaskMark task={task} metadata /> : undefined}
        title={taskHeading(task)}
        extra={<>
          {remote.delivery === "rejected" && <span className="text-failed line-clamp-2 text-xs">{remote.error}</span>}
          <DeletionPending remote={remote} />
        </>}
        meta={<>
          <RemoteStatus remote={remote} className="shrink" />{" "}
          {agent && <TaskCli task={task} variant="plain" />}{" "}
          <span className="min-w-0 truncate">{remote.project_name}</span>{" "}
          <span className="ml-auto shrink-0 tabular-nums"><SidebarDate iso={remote.created_at} /></span>
        </>}
      />
    </ListboxItem>
  );
});
