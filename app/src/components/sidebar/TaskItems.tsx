import { memo, useEffect, useMemo } from "react";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { WorkflowIcon } from "lucide-react";
import { isSettled, type Project, type Task } from "@/api";
import { useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { taskHeading, taskName } from "@/lib/task-name";
import { setSubtasksOpen, useSidebarState } from "@/lib/sidebar-state";
import { aggregateStatus, childProgress, nestSubtasks, type NestedTask } from "@/lib/task-tree";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { TaskDuration } from "@/components/LiveTime";
import { SidebarRow } from "@/components/SidebarRow";
import { StatusDot } from "@/components/StatusBadge";
import { RUN_LOOK } from "@/components/workflows/WorkflowStatus";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { useWorkflowRuns } from "@/lib/daemon/workflows";
import { groupRuns, runGroupKey } from "@/lib/run-groups";
import { runStatus } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";
import { EntryMenu, NestedToggle, PinnedMark, ProjectShortcut, RowState, Section, ShowMore, SidebarDate, SubtaskMark, SUBTASKS_PREFIX, useLimited } from "./sidebar-parts";

export function TaskItems({ project, tasks, filtered, label, stateKey }: { project?: Project; tasks: Task[]; filtered: boolean; label: string; stateKey: string }) {
  const { t: translate } = useTranslation();
  // Só a tarefa desta lista: abrir a de outro projeto, ou uma conversa avulsa, não redesenha esta.
  const current = useParams({ strict: false, select: ({ taskId }) => taskId && tasks.some((task) => task.id === taskId) ? taskId : undefined });
  const navigate = useNavigate();
  const flip = useFlip<HTMLDivElement>({ enter: false });
  const expanded = useSidebarState((s) => s.subtasks);
  // Fixadas primeiro; dentro de cada grupo, a ordem do daemon (mais novas antes). As subtarefas
  // ficam dentro da tarefa principal da árvore delas.
  const nested = useMemo(
    () => nestSubtasks([...tasks].sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned))),
    [tasks],
  );
  // As tarefas de uma execução de workflow ficam juntas numa linha: uma receita abre uma por parte e outra por revisão.
  const entries = useMemo(() => groupRuns(nested), [nested]);
  const holds = (n: NestedTask) => n.task.id === current || n.subtasks.some((s) => s.id === current);
  const selected = entries.findIndex((entry) => entry.tasks.some(holds));
  const holder = selected >= 0 ? entries[selected]!.tasks.find(holds)! : undefined;
  const selectedParent = holder && holder.task.id !== current ? holder.task.id : undefined;
  const selectedRun = selected >= 0 ? entries[selected]!.run : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(selectedParent, true);
    if (selectedRun) setSubtasksOpen(runGroupKey(selectedRun), true);
  }, [selectedParent, selectedRun]);
  const page = useLimited(entries, selected);
  const taskRows = ({ task, subtasks }: NestedTask, prefix?: string) => {
    const open = !!expanded[task.id];
    const items = [<TaskOption key={task.id} task={task} nested={prefix !== undefined} prefix={prefix} />];
    if (subtasks.length > 0) {
      items.push(<SubtasksToggle key={`${SUBTASKS_PREFIX}${task.id}`} parent={task} subtasks={subtasks} open={open} />);
      if (open) items.push(...subtasks.map((sub) => <TaskOption key={sub.id} task={sub} nested />));
    }
    return items;
  };

  return (
    <Section title={translate("sidebar.taskCount", { count: entries.length })} stateKey={stateKey} reveal={selected >= 0}
      action={project && <ProjectShortcut project={project} />}>
        {tasks.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate(filtered ? "sidebar.noMatchingTasks" : "sidebar.noTasks")}</p> : (
          <Listbox
            ref={flip}
            aria-label={translate("sidebar.projectTasks", { name: label })}
            className="task-list"
            value={current ?? null}
            onValueChange={(id) => {
              if (typeof id !== "string") return;
              if (id.startsWith(SUBTASKS_PREFIX)) {
                const parent = id.slice(SUBTASKS_PREFIX.length);
                setSubtasksOpen(parent, !expanded[parent]);
              } else if (id.startsWith(RUN_PREFIX)) {
                navigate({ to: "/workflows", search: (s) => ({ ...validateRootSearch(s), tab: "runs", run: id.slice(RUN_PREFIX.length) }) });
              } else navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s });
            }}
          >
            {page.visible.flatMap(({ run, name, tasks: inside }) => {
              if (!run) return inside.flatMap((n) => taskRows(n));
              const key = runGroupKey(run);
              const open = !!expanded[key];
              return [
                <RunOption key={RUN_PREFIX + run} run={run} name={name} tasks={inside.map((n) => n.task)} />,
                <RunToggle key={SUBTASKS_PREFIX + key} value={SUBTASKS_PREFIX + key} tasks={inside.map((n) => n.task)} open={open} />,
                ...(open ? inside.flatMap((n) => taskRows(n, `${name}: `)) : []),
              ];
            })}
          </Listbox>
        )}
        <ShowMore {...page} />
    </Section>
  );
}

const RUN_PREFIX = "run:";

/** A execução de um workflow: abre a tela dela. Fora da lista (muito antiga), o estado é o das tarefas. */
function RunOption({ run, name, tasks }: { run: string; name: string; tasks: Task[] }) {
  const { t } = useTranslation();
  const found = useWorkflowRuns().data?.find((item) => item.id === run);
  const status = found ? RUN_LOOK[runStatus(found)] : aggregateStatus(tasks) ?? "completed";
  const state = found ? t(`workflows.status.${runStatus(found)}`) : t(`task.status.${status}`);
  // O que a pessoa pediu: é o que distingue duas execuções do mesmo workflow.
  const request = Object.values(found?.inputs ?? {}).find((value) => value.trim())?.trim().split("\n", 1)[0];
  return (
    <div className="av-entry relative min-w-0">
      <ListboxItem value={RUN_PREFIX + run} label={name} title={[t("sidebar.openRun", { name }), request].filter(Boolean).join("\n")}
        className="av-enter av-sidebar-row group flex w-full min-w-0 flex-col rounded-md text-left">
        <SidebarRow
          mark={<WorkflowIcon aria-hidden className="text-muted-fg size-4" />}
          title={name}
          extra={request && <span className="text-muted-fg line-clamp-2 text-xs">{request}</span>}
          meta={<>
            <StatusDot status={status} title={state} />
            <span className={cx(status === "waiting" ? "text-waiting" : "sr-only")}>{state}</span>
            <span className="ml-auto shrink-0 tabular-nums"><SidebarDate iso={tasks.at(-1)!.created_at} /></span>
          </>}
        />
      </ListboxItem>
    </div>
  );
}

function RunToggle({ value, tasks, open }: { value: string; tasks: Task[]; open: boolean }) {
  const { t } = useTranslation();
  const status = aggregateStatus(tasks) ?? "completed";
  const state = t(`task.status.${status}`);
  return (
    <NestedToggle value={value} name={t(open ? "sidebar.hideRunTasks" : "sidebar.showRunTasks", { count: tasks.length, status: state })}
      total={tasks.length} text={t("sidebar.runTaskCount", { count: tasks.length })} open={open} mark={<StatusDot status={status} title={state} />} />
  );
}

/** A linha "↳ N" de uma tarefa com subtarefas: estado agregado e quantas são; abre e fecha a lista. */
function SubtasksToggle({ parent, subtasks, open }: { parent: Task; subtasks: Task[]; open: boolean }) {
  const { t } = useTranslation();
  const status = aggregateStatus(subtasks) ?? "completed";
  const state = t(`task.status.${status}`);
  return (
    <NestedToggle
      value={`${SUBTASKS_PREFIX}${parent.id}`}
      name={t(open ? "sidebar.hideSubtasks" : "sidebar.showSubtasks", { count: subtasks.length, status: state })}
      total={subtasks.length}
      text={t("sidebar.subtaskCount", { count: subtasks.length })}
      open={open}
      mark={<StatusDot status={status} title={state} />}
    />
  );
}

const TaskOption = memo(function TaskOption({ task: t, nested = false, prefix }: {
  task: Task;
  nested?: boolean;
  /** O começo do título que a linha de cima já diz. */
  prefix?: string;
}) {
  const { t: translate } = useTranslation();
  const heading = taskHeading(t);
  return (
    <TaskMenu task={t}>
      <div className={cx("av-entry relative min-w-0", nested && "ms-4")}>
        <ListboxItem
          value={t.id}
          label={taskName(t)}
          title={taskHeading(t)}
          data-flip-id={t.id}
          data-settled={isSettled(t.status) ? "true" : undefined}
          className="av-enter av-sidebar-row group flex w-full min-w-0 flex-col rounded-md text-left"
        >
          <SidebarRow
            mark={<TaskMark task={t} metadata />}
            title={<><PinnedMark task={t} />{prefix && heading.startsWith(prefix) ? heading.slice(prefix.length) : heading}</>}
            extra={<>
              <RowState task={t} />
              {t.status === "waiting" && <WaitingProgress id={t.id} />}{" "}
            </>}
            meta={<>
              <StatusDot status={t.status} title={translate(`task.status.${t.status}`)} />
              <span className="sr-only">{translate(`task.status.${t.status}`)}: </span>
              <TaskCli task={t} variant="plain" />{" "}
              {t.role && <span className="min-w-0 truncate capitalize">{t.role}</span>}{" "}
              {/* Aninhada, a subtarefa já está sob a linha "↳ N subtarefas"; o selo só vale solta (filtros). */}
              {t.parent_id && !nested && <SubtaskMark />}{" "}
              {t.turns > 1 && <span className="shrink-0 tabular-nums">{translate("sidebar.turnCount", { count: t.turns })}</span>}{" "}
              <span className="ml-auto shrink-0 tabular-nums">
                {isSettled(t.status) ? <SidebarDate iso={t.created_at} /> : <TaskDuration task={t} />}
              </span>
            </>}
          />
        </ListboxItem>
        <EntryMenu name={taskName(t)} />
      </div>
    </TaskMenu>
  );
});

/** "Aguardando subtarefas · 3/10", a barra e quantas rodam e esperam na fila. */
function WaitingProgress({ id }: { id: string }) {
  const { t } = useTranslation();
  // De todas as carregadas, não só das filtradas: em Ativas, as filhas que acabaram saem da lista e contam. Só a linha
  // que espera acompanha a lista inteira; as outras não são refeitas a cada mudança de uma tarefa qualquer.
  const loaded = useTasks().data;
  const progress = useMemo(() => childProgress((loaded ?? []).filter((task) => task.parent_id === id)).get(id), [loaded, id]);
  const label = t("task.status.waiting");
  if (!progress) return <span className="text-waiting ps-4 text-xs">{label} </span>;
  const { total, settled, running, queued } = progress;
  const detail = [
    running > 0 && t("task.tree.count.running", { count: running }),
    queued > 0 && t("task.tree.count.queued", { count: queued }),
  ].filter(Boolean).join(" · ");
  return (
    <span className="flex min-w-0 flex-col gap-1 ps-4 text-xs">
      <span className="text-waiting tabular-nums">{label} {t("task.childProgress", { done: settled, total })} </span>
      <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
        <span className="av-bar bg-waiting block h-full rounded-pill" style={{ width: `${(settled / total) * 100}%` }} />
      </span>
      {detail && <span className="text-muted-fg tabular-nums">{detail} </span>}
    </span>
  );
}
