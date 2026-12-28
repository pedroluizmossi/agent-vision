import { memo, useEffect, useMemo } from "react";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { isSettled, type Project, type Task } from "@/api";
import { useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { taskHeading, taskName } from "@/lib/task-name";
import { setSubtasksOpen, useSidebarState } from "@/lib/sidebar-state";
import { aggregateStatus, childProgress, nestSubtasks, type ChildProgress } from "@/lib/task-tree";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { TaskDuration } from "@/components/LiveTime";
import { SidebarRow } from "@/components/SidebarRow";
import { StatusDot } from "@/components/StatusBadge";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { EntryMenu, NestedToggle, PinnedMark, ProjectShortcut, RowState, Section, ShowMore, SidebarDate, SubtaskMark, SUBTASKS_PREFIX, useLimited } from "./sidebar-parts";

export function TaskItems({ project, tasks, filtered, label, stateKey }: { project?: Project; tasks: Task[]; filtered: boolean; label: string; stateKey: string }) {
  const { t: translate } = useTranslation();
  // Só a tarefa desta lista: abrir a de outro projeto, ou uma conversa avulsa, não redesenha esta.
  const current = useParams({ strict: false, select: ({ taskId }) => taskId && tasks.some((task) => task.id === taskId) ? taskId : undefined });
  const navigate = useNavigate();
  const flip = useFlip<HTMLDivElement>({ enter: false });
  const expanded = useSidebarState((s) => s.subtasks);
  // De todas as carregadas, não só das filtradas: em Ativas, as filhas que acabaram saem da lista e contam.
  const loaded = useTasks().data;
  const progress = useMemo(() => childProgress(loaded ?? []), [loaded]);
  // Fixadas primeiro; dentro de cada grupo, a ordem do daemon (mais novas antes). As subtarefas
  // ficam dentro da tarefa principal da árvore delas.
  const nested = useMemo(
    () => nestSubtasks([...tasks].sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned))),
    [tasks],
  );
  const selected = nested.findIndex((n) => n.task.id === current || n.subtasks.some((s) => s.id === current));
  const selectedParent = selected >= 0 && nested[selected]!.task.id !== current ? nested[selected]!.task.id : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(selectedParent, true);
  }, [selectedParent]);
  const page = useLimited(nested, selected);

  return (
    <Section title={translate("sidebar.taskCount", { count: nested.length })} stateKey={stateKey} reveal={selected >= 0}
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
              } else navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s });
            }}
          >
            {page.visible.flatMap(({ task, subtasks }) => {
              const open = !!expanded[task.id];
              const items = [<TaskOption key={task.id} task={task} progress={progress.get(task.id)} />];
              if (subtasks.length > 0) {
                items.push(<SubtasksToggle key={`${SUBTASKS_PREFIX}${task.id}`} parent={task} subtasks={subtasks} open={open} />);
                if (open) items.push(...subtasks.map((sub) => <TaskOption key={sub.id} task={sub} progress={progress.get(sub.id)} nested />));
              }
              return items;
            })}
          </Listbox>
        )}
        <ShowMore {...page} />
    </Section>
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

const TaskOption = memo(function TaskOption({ task: t, progress, nested = false }: { task: Task; progress?: ChildProgress; nested?: boolean }) {
  const { t: translate } = useTranslation();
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
            title={<><PinnedMark task={t} />{taskHeading(t)}</>}
            extra={<>
              <RowState task={t} />
              {t.status === "waiting" && <WaitingProgress progress={progress} />}{" "}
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
function WaitingProgress({ progress }: { progress?: ChildProgress }) {
  const { t } = useTranslation();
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
