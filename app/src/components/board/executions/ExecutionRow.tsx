import { MenuItem } from "@ui-sdk/react/menu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { memo, useId, useState } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { CheckIcon, ChevronRightIcon, MessagesSquareIcon } from "lucide-react";
import type { PlannedWorkItem, PlannedWorkLink, Task } from "@/api";
import type { Column } from "@/lib/board";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { cx } from "@/lib/cx";
import { useModelName } from "@/lib/daemon";
import { count } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { StatusDot } from "@/components/StatusBadge";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { LabelList } from "@/components/TaskLabels";
import { CELL, taskSearch } from "./list-view";
import { RowActions, type RowAction } from "./RowActions";
import { RowDetails } from "./RowDetails";
import { RowItem } from "./RowItem";
import { RowNow } from "./RowNow";
import { RowTime } from "./RowTime";
import { SubtaskSummary } from "./SubtaskSummary";
import { TreeProgress } from "./TreeProgress";
import { useTreeSummary } from "./use-tree-summary";

/** O que a linha pede à lista. Um objeto só e estável, para o `memo` da linha valer. */
export interface RowOps {
  act: (action: RowAction, task: Task) => void;
  label: (label: string) => void;
  item: (id: string) => void;
  cursor: (id: string) => void;
  pick: (column: Column, id: string, on: boolean, range: boolean) => void;
}

interface Props {
  task: Task;
  /** Nome do projeto, sempre nos detalhes; a célula só com `showProject`. */
  project: string | undefined;
  showProject: boolean;
  showItem: boolean;
  /** O planejamento já chegou: sem item, dá para dizer "avulsa". */
  workReady: boolean;
  item: PlannedWorkItem | undefined;
  feature: string | undefined;
  link: PlannedWorkLink | undefined;
  /** `undefined` fora do modo de seleção. */
  selected: boolean | undefined;
  /** Em foco pelo teclado. */
  cursor: boolean;
  /** Alguma subtarefa dela está carregada na lista. */
  hasSubtasks: boolean;
  ops: RowOps;
}

export const ExecutionRow = memo(function ExecutionRow({
  task, project, showProject, showItem, workReady, item, feature, link, selected, cursor, hasSubtasks, ops,
}: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const tree = useTreeSummary(task, hasSubtasks);
  const title = taskTitle(task);
  const modelName = useModelName(task.agent, task.model) ?? task.model;
  const model = [modelName, task.effort].filter(Boolean).join(" · ");
  const price = costText(taskParts(task), useCostDisplay());
  const work = showItem && workReady ? { item, feature, link } : undefined;
  const cell = "py-1.5 text-xs";
  return (
    <>
      <TaskMenu task={task} onCancel={() => ops.act("cancel", task)} onRetry={() => ops.act("retry", task)} extra={task.status === "review" &&
        <MenuItem onSelect={() => ops.act("merge", task)} data-agent-confirm={t("review.mergeTitle")}>{t("review.merge")}</MenuItem>}>
        <div
          role="row"
          data-task-row={task.id}
          data-flip-id={task.id}
          data-status={task.status}
          data-selected={selected ? "" : undefined}
          data-cursor={cursor ? "" : undefined}
          onFocus={() => {
            ops.cursor(task.id);
            tree.peek();
          }}
          onPointerEnter={tree.peek}
          className="av-enter border-line hover:bg-muted/40 data-selected:bg-primary/5 data-cursor:outline-primary flex scroll-mt-16 flex-wrap items-start gap-x-3 border-b px-2 data-cursor:outline-2 @xl:flex-nowrap data-cursor:-outline-offset-2"
        >
          <div role="cell" className={cx(CELL.agent, cell)}>
            <div className="flex items-center gap-1.5">
              <TaskMark task={task} metadata />
              <TaskCli task={task} />
            </div>
            {model && <p className="text-muted-fg truncate" title={t("board.model")}>{model}</p>}
          </div>
          <div role="cell" className={cx(CELL.title, cell)}>
            <div className="flex min-w-0 items-center gap-1.5">
              {selected !== undefined && (
                <Checkbox
                  checked={selected}
                  aria-label={t("board.selectTask", { title })}
                  onCheckedChange={(checked, details) => {
                    const event = details.event;
                    ops.pick(task.status, task.id, checked === true, !!event && "shiftKey" in event && event.shiftKey === true);
                  }}
                  className="shrink-0"
                >
                  <CheckboxIndicator>
                    <CheckIcon aria-hidden />
                  </CheckboxIndicator>
                </Checkbox>
              )}
              <Button
                aria-label={t("executions.details", { title })}
                aria-expanded={open}
                aria-controls={open ? detailsId : undefined}
                onClick={() => setOpen(!open)}
                className="text-muted-fg size-5 min-h-0 shrink-0 border-transparent bg-transparent p-0 shadow-none"
              >
                <ChevronRightIcon aria-hidden className={cx("size-3.5", open && "rotate-90")} />
              </Button>
              <StatusDot status={task.status} />
              <Link
                to="/tasks/$taskId"
                params={{ taskId: task.id }}
                search={taskSearch}
                data-task-link=""
                title={title}
                className={cx("min-w-0 truncate text-sm font-medium no-underline hover:underline", task.role && "first-letter:uppercase")}
              >
                {title}
              </Link>
              {task.turns > 1 && (
                <span
                  className="text-muted-fg inline-flex shrink-0 items-center gap-1 tabular-nums"
                  title={t("board.turns", { count: task.turns })}
                >
                  <MessagesSquareIcon aria-hidden className="size-3" />
                  <span className="sr-only">{t("board.turns", { count: task.turns })}</span>
                  <span aria-hidden>{count(task.turns)}</span>
                </span>
              )}
            </div>
            <div className="flex min-w-0 flex-col gap-1 ps-6.5">
              {task.role && <p className="text-muted-fg truncate" title={task.prompt}>{task.prompt}</p>}
              <LabelList labels={task.labels} onPick={ops.label} />
              {tree.subtasks && tree.subtasks.length > 0 && <SubtaskSummary subtasks={tree.subtasks} />}
              {tree.summary && (
                <div className="max-w-sm">
                  <TreeProgress summary={tree.summary} hideDone={!!tree.subtasks} />
                </div>
              )}
            </div>
          </div>
          {showItem && (
            <div role="cell" className={cx(CELL.item, cell)}>
              {work && <RowItem task={task} {...work} onItem={ops.item} />}
            </div>
          )}
          {showProject && (
            <div role="cell" className={cx(CELL.project, cell, "text-muted-fg truncate")} title={project}>{project}</div>
          )}
          <div role="cell" className={cx(CELL.now, "ps-6.5 pb-1.5 text-xs empty:hidden @xl:ps-0 @xl:pt-1.5")}><RowNow task={task} /></div>
          <div role="cell" className={cx(CELL.time, cell, "text-muted-fg tabular-nums")}><RowTime task={task} /></div>
          <div role="cell" className={cx(CELL.cost, cell, "text-muted-fg tabular-nums")}>{price}</div>
          <div role="cell" className={cx(CELL.actions, "py-1")}><RowActions task={task} onAction={ops.act} /></div>
        </div>
      </TaskMenu>
      {open && (
        <div role="row" id={detailsId}>
          <div role="cell" aria-label={t("executions.details", { title })}>
            <RowDetails task={task} model={model} project={project} work={work} onItem={ops.item} />
          </div>
        </div>
      )}
    </>
  );
});
