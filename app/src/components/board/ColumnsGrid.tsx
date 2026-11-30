import { useEffect, useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckCheckIcon, ChevronsLeftRightIcon, ChevronsRightLeftIcon } from "lucide-react";
import type { Task, TaskCounts } from "@/api";
import { useNow } from "@/hooks/use-now";
import { COLUMNS, DROP_HINT, dropAction, rootsWithSubtasks, type Column } from "@/lib/board";
import { useUserSettings } from "@/lib/settings-context";
import { useBoardSubtasks, useProjects } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { count } from "@/lib/format";
import { taskTitle, useTaskActions } from "@/lib/task-actions";
import { ReviewDialog } from "@/components/ReviewDialog";
import { BoardList, BoardRoot } from "./board-parts";
import { TaskCard } from "./TaskCard";
import { COLUMN_BG, columnTotal, useColumnLabel, type ColumnQuery, type ColumnsView } from "./board-view";

/** As colunas de um grupo de cartões, com arrastar e soltar. */
export function ColumnsGrid({
  lists,
  byId,
  counts,
  queries,
  collapsed,
  onToggleColumn,
  onLabel,
  showProject,
  selection,
  cursor,
  onCursor,
  lane = false,
  className,
}: ColumnsView & {
  lists: Record<Column, string[]>;
  byId: Map<string, Task>;
  /** Totais do daemon; sem eles, o cabeçalho conta o que está carregado. */
  counts?: TaskCounts;
  /** Sem elas, a coluna não oferece carregar mais. */
  queries?: Record<Column, ColumnQuery>;
  showProject: boolean;
  lane?: boolean;
  className?: string;
}) {
  const { t } = useTranslation();
  const label = useColumnLabel();
  const projects = useProjects().data ?? [];
  const actions = useTaskActions();
  const now = useNow();
  const [reviewing, setReviewing] = useState<Task | null>(null);
  // Uma referência só para as colunas todas: o cartão que muda de coluna desliza até a nova.
  const flip = useFlip<HTMLDivElement>({ enter: false });

  const source = useId();
  const register = selection?.register;
  useEffect(() => register?.(source, byId), [register, source, byId]);

  // A versão mais nova da tarefa, que o WebSocket mantém na coluna.
  const reviewed = reviewing && (byId.get(reviewing.id) ?? reviewing);
  const grouped = !useUserSettings().boardSubtasks;
  const recentSubtasks = useBoardSubtasks(grouped).data;
  const parents = useMemo(
    () => rootsWithSubtasks([...byId.values(), ...(grouped ? (recentSubtasks ?? []) : [])]),
    [byId, grouped, recentSubtasks],
  );

  return (
    <>
      <BoardRoot
        ref={flip}
        aria-label={t("board.label")}
        data-board-root=""
        lists={lists}
        accepts={(_key, from, to) => dropAction(from as Column, to as Column) !== null}
        onMove={({ key, from, to }) => {
          const task = byId.get(key);
          const action = dropAction(from as Column, to as Column);
          if (task && action) void actions[action](task);
        }}
        itemLabel={(key) => {
          const task = byId.get(key);
          return task && taskTitle(task);
        }}
        listLabel={(list) => label(list as Column)}
        message={(m) => t(`board.message.${m.type}`, { label: m.label, list: m.list })}
        className={cx("flex gap-3 overflow-x-auto", className)}
      >
        {(state) =>
          COLUMNS.map((column) => {
            const query = queries?.[column];
            const ids = state.lists[column] ?? [];
            const loaded = lists[column]?.length ?? 0;
            const total = columnTotal(counts, column);
            // Estados de espera: sem cartões, a coluna só ocuparia espaço.
            if ((column === "waiting" || column === "blocked") && !loaded && !total && ids.length === 0) return null;
            const hint = DROP_HINT[column];
            const folded = collapsed.includes(column);
            const name = label(column);
            const allSelected = ids.length > 0 && ids.every((id) => selection?.selected.has(id));
            return (
              <section
                key={column}
                aria-label={name}
                data-collapsed={folded ? "" : undefined}
                className={cx(
                  "group/col border-line bg-muted/40 flex min-h-0 flex-col rounded-xl border",
                  folded ? "w-11 flex-none" : "min-w-56 flex-1",
                )}
              >
                <h2
                  className={cx(
                    "flex items-center gap-2 px-2 pt-2 pb-1 text-sm font-semibold",
                    folded && "flex-col",
                  )}
                >
                  <Button
                    aria-expanded={!folded}
                    aria-label={t(folded ? "board.expand" : "board.collapse", { list: name })}
                    title={t(folded ? "board.expand" : "board.collapse", { list: name })}
                    onClick={() => onToggleColumn(column)}
                    className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
                  >
                    {folded ? (
                      <ChevronsLeftRightIcon aria-hidden className="size-3.5" />
                    ) : (
                      <ChevronsRightLeftIcon aria-hidden className="size-3.5" />
                    )}
                  </Button>
                  <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", COLUMN_BG[column])} />
                  <span className={cx("truncate", folded && "[writing-mode:vertical-rl]")}>{name}</span>
                  <span
                    className={cx("text-muted-fg text-xs font-normal tabular-nums", !folded && "ms-auto")}
                  >
                    {total != null && total > loaded && !folded
                      ? t("board.countOf", { shown: loaded, total })
                      : count(total ?? loaded)}
                  </span>
                  {selection && !folded && ids.length > 0 && (
                    <Button
                      aria-label={t(allSelected ? "board.deselectColumn" : "board.selectColumn", { list: name })}
                      title={t(allSelected ? "board.deselectColumn" : "board.selectColumn", { list: name })}
                      onClick={() => selection.set(ids, !allSelected)}
                      className={cx(
                        "size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none",
                        allSelected ? "text-primary" : "text-muted-fg",
                      )}
                    >
                      <CheckCheckIcon aria-hidden className="size-3.5" />
                    </Button>
                  )}
                </h2>
                {hint && (
                  <p className="text-primary hidden px-3 text-xs font-medium group-has-data-accepts/col:block">
                    {t(`board.drop.${hint}`)}
                  </p>
                )}
                <BoardList
                  value={column}
                  data-board-column={column}
                  aria-label={name}
                  data-empty-label={folded ? undefined : t("board.empty")}
                  className={cx(
                    "m-1 flex flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain rounded-lg p-1",
                    lane ? "max-h-96 min-h-16" : "min-h-24",
                    "outline-primary -outline-offset-2 data-accepts:outline-2 data-accepts:outline-dashed data-over:bg-primary/10",
                    "empty:before:text-muted-fg empty:before:p-2 empty:before:text-xs empty:before:content-[attr(data-empty-label)]",
                  )}
                >
                  {!folded &&
                    ids.map((id) => {
                      const task = byId.get(id);
                      return (
                        task && (
                          <TaskCard
                            key={id}
                            task={task}
                            projects={projects}
                            now={now}
                            showProject={showProject}
                            onReview={() => setReviewing(task)}
                            onLabel={onLabel}
                            selected={selection && selection.selected.has(id)}
                            onSelect={(on, range) => selection?.pick(ids, id, on, range)}
                            cursor={cursor === id}
                            onCursor={() => onCursor(id)}
                            hasSubtasks={parents.has(id)}
                          />
                        )
                      );
                    })}
                </BoardList>
                {!folded && query?.hasNextPage && (
                  <Button
                    onClick={() => void query.fetchNextPage()}
                    disabled={query.isFetchingNextPage}
                    aria-label={t("board.loadMoreIn", { list: name })}
                    className="m-1 mt-0 text-xs"
                  >
                    {t(query.isFetchingNextPage ? "board.loadingMore" : "board.loadMore")}
                  </Button>
                )}
              </section>
            );
          })
        }
      </BoardRoot>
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
