import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckCheckIcon, ChevronRightIcon } from "lucide-react";
import type { PlannedWorkItem, Task, TaskCounts } from "@/api";
import { COLUMNS, rootsWithSubtasks, type Column } from "@/lib/board";
import { cx } from "@/lib/cx";
import { useBoardSubtasks, useProjects } from "@/lib/daemon";
import { count } from "@/lib/format";
import { cardWork, workOf, type WorkIndex } from "@/lib/planned-work";
import { projectOf } from "@/lib/projects";
import { useUserSettings } from "@/lib/settings-context";
import { useTaskActions } from "@/lib/task-actions";
import { useFlip } from "@/lib/use-flip";
import { ReviewDialog } from "@/components/ReviewDialog";
import { StatusDot } from "@/components/StatusBadge";
import { ExecutionRow, type RowOps } from "./ExecutionRow";
import { CELL, type ColumnQuery, type ListView } from "./list-view";
import { defineControl } from "@/lib/control-actions";

const toggleColumnAction = defineControl("executionsList.toggleColumn", "contextMenu.actions");
const selectAllAction = defineControl("executionsList.selectAll", "contextMenu.actions");
const loadMoreInAction = defineControl("executionsList.loadMoreIn", "board.loadMoreIn");


function featureOf(index: WorkIndex, item: PlannedWorkItem): string | undefined {
  const shown = cardWork(index, item);
  return shown.id === item.id ? undefined : shown.title;
}

/** Uma tabela de execuções, com um grupo de linhas por estado; estado vazio não ocupa espaço. */
export function ExecutionsList({
  label,
  lists,
  byId,
  counts,
  queries,
  showProject,
  view,
}: {
  label: string;
  lists: Record<Column, string[]>;
  byId: Map<string, Task>;
  /** Totais do daemon; sem eles, o cabeçalho conta o que está carregado. */
  counts?: TaskCounts;
  /** Sem elas, o grupo não oferece carregar mais. */
  queries?: Record<Column, ColumnQuery>;
  showProject: boolean;
  view: ListView;
}) {
  const { t } = useTranslation();
  const { selection, cursor, work, collapsed } = view;
  const projects = useProjects().data;
  const actions = useTaskActions();
  const [reviewing, setReviewing] = useState<Task | null>(null);
  // Uma referência só para os grupos todos: a linha que muda de estado desliza até o novo.
  const flip = useFlip<HTMLDivElement>({ enter: false });

  const source = useId();
  const register = selection?.register;
  useEffect(() => register?.(source, byId), [register, source, byId]);

  // A versão mais nova da tarefa, que o WebSocket mantém no grupo.
  const reviewed = reviewing && (byId.get(reviewing.id) ?? reviewing);
  const grouped = !useUserSettings().boardSubtasks;
  const recentSubtasks = useBoardSubtasks(grouped).data;
  const parents = useMemo(
    () => rootsWithSubtasks([...byId.values(), ...(grouped ? (recentSubtasks ?? []) : [])]),
    [byId, grouped, recentSubtasks],
  );

  const latest = useRef({ view, lists, actions });
  latest.current = { view, lists, actions };
  const ops = useMemo<RowOps>(
    () => ({
      act: (action, task) => {
        if (action === "review") setReviewing(task);
        else void latest.current.actions[action](task);
      },
      label: (value) => latest.current.view.onLabel(value),
      item: (id) => latest.current.view.onItem(id),
      cursor: (id) => latest.current.view.onCursor(id),
      pick: (column, id, on, range) => latest.current.view.selection?.pick(latest.current.lists[column], id, on, range),
    }),
    [],
  );

  const head = (text: string, className: string) => (
    <div role="columnheader" className={cx(className, "py-1.5")}>{text}</div>
  );
  return (
    <>
      <div ref={flip} role="table" aria-label={label}>
        <div role="rowgroup" className="bg-bg sticky top-0 z-2">
          <div role="row" className="text-muted-fg flex gap-3 px-2 text-xs font-medium">
            {head(t("executions.col.agent"), CELL.agent)}
            {head(t("executions.col.execution"), CELL.title)}
            {work && head(t("executions.col.item"), CELL.item)}
            {showProject && head(t("executions.col.project"), CELL.project)}
            {head(t("executions.col.now"), cx(CELL.now, "hidden @xl:block"))}
            {head(t("executions.col.time"), CELL.time)}
            {head(t("executions.col.cost"), CELL.cost)}
            <div role="columnheader" className={CELL.actions}>
              <span className="sr-only">{t("executions.col.actions")}</span>
            </div>
          </div>
        </div>
        {COLUMNS.map((column) => {
          const ids = lists[column];
          const total = Math.max(counts?.[column] ?? 0, ids.length);
          if (total === 0) return null;
          const query = queries?.[column];
          const folded = collapsed.includes(column);
          const name = t(`task.status.${column}`);
          const allSelected = ids.length > 0 && ids.every((id) => selection?.selected.has(id));
          const fold = t(folded ? "board.expand" : "board.collapse", { list: name });
          const pickAll = t(allSelected ? "board.deselectColumn" : "board.selectColumn", { list: name });
          return (
            <div key={column} role="rowgroup" aria-label={name} data-board-column={column}>
              <div role="row" className="border-line bg-muted border-y">
                <div role="rowheader" className="flex items-center gap-2 px-2 py-1 text-sm font-semibold">
                  <Button
                    aria-expanded={!folded}
                    aria-label={fold}
                    title={fold}
                    {...toggleColumnAction.button(() => view.onToggleColumn(column))}
                    className="text-muted-fg size-6 min-h-0 shrink-0 border-transparent bg-transparent p-0 shadow-none"
                  >
                    <ChevronRightIcon aria-hidden className={cx("size-3.5", !folded && "rotate-90")} />
                  </Button>
                  <StatusDot status={column} />
                  <span>{name}</span>
                  <span className="text-muted-fg text-xs font-normal tabular-nums">
                    {!folded && total > ids.length ? t("board.countOf", { shown: ids.length, total }) : count(total)}
                  </span>
                  {selection && !folded && ids.length > 0 && (
                    <Button
                      aria-label={pickAll}
                      title={pickAll}
                      {...selectAllAction.button(() => selection.set(ids, !allSelected))}
                      className={cx(
                        "size-6 min-h-0 shrink-0 border-transparent bg-transparent p-0 shadow-none",
                        allSelected ? "text-primary" : "text-muted-fg",
                      )}
                    >
                      <CheckCheckIcon aria-hidden className="size-3.5" />
                    </Button>
                  )}
                </div>
              </div>
              {!folded &&
                ids.map((id) => {
                  const task = byId.get(id);
                  if (!task) return null;
                  const item = work ? workOf(work.index, task) : undefined;
                  return (
                    <ExecutionRow
                      key={id}
                      task={task}
                      project={projectOf(task.cwd, projects ?? [])?.name}
                      showProject={showProject}
                      showItem={!!work}
                      workReady={!!work?.ready}
                      item={item}
                      feature={work && item ? featureOf(work.index, item) : undefined}
                      link={item && work?.index.links.get(item.id)}
                      selected={selection && selection.selected.has(id)}
                      cursor={cursor === id}
                      hasSubtasks={parents.has(id)}
                      ops={ops}
                    />
                  );
                })}
              {!folded && query?.hasNextPage && (
                <div role="row">
                  <div role="cell" className="py-1 text-center">
                    <Button
                      {...loadMoreInAction.button(() => void query.fetchNextPage(), { disabled: query.isFetchingNextPage })}
                      aria-label={t("board.loadMoreIn", { list: name })}
                      className="h-7 min-h-0 text-xs"
                    >
                      {t(query.isFetchingNextPage ? "board.loadingMore" : "board.loadMore")}
                    </Button>
                  </div>
                </div>
              )}
            </div>
          );
        })}
      </div>
      {reviewed?.worktree && (
        <ReviewDialog
          task={reviewed}
          worktree={reviewed.worktree}
          open
          onOpenChange={(open) => !open && setReviewing(null)}
        />
      )}
    </>
  );
}
