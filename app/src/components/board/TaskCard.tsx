import { useCallback, useMemo, useState } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { useQuery } from "@tanstack/react-query";
import {
  BrainIcon,
  CheckIcon,
  EllipsisIcon,
  ExternalLinkIcon,
  GitBranchIcon,
  GitMergeIcon,
  MessageSquareIcon,
  MessagesSquareIcon,
  RotateCcwIcon,
  SquareIcon,
  TimerIcon,
  WrenchIcon,
} from "lucide-react";
import { api, isIdle, isSettled, type Project, type Task } from "@/api";
import { columnOf, currentActivity } from "@/lib/board";
import { useUserSettings } from "@/lib/settings-context";
import { keys, useModelName, useTaskActivity, useTaskReview } from "@/lib/daemon";
import { summarizeTree } from "@/lib/task-tree";
import { cx } from "@/lib/cx";
import { count, duration, relative } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { projectOf } from "@/lib/projects";
import { taskTitle, useTaskActions } from "@/lib/task-actions";
import { StallBadge } from "@/components/StallBadge";
import { WorkItemLink } from "@/components/WorkItems";
import { sourceKey } from "@/lib/work-items";
import { LabelList } from "@/components/TaskLabels";
import { AgentChip } from "@/components/StatusBadge";
import { TaskWorkChip } from "@/components/WorkTrail";
import { WaitReason } from "@/components/WaitReason";
import { BoardCard } from "./board-parts";
import { SubtaskSummary } from "./SubtaskSummary";
import { TreeProgress } from "./TreeProgress";
import { COLUMN_BG } from "./board-view";

export function TaskCard({
  task,
  projects,
  now,
  showProject,
  onReview,
  onLabel,
  selected,
  onSelect,
  cursor,
  onCursor,
  hasSubtasks,
}: {
  task: Task;
  projects: Project[];
  now: number;
  showProject: boolean;
  onReview: () => void;
  onLabel: (label: string) => void;
  /** `undefined` fora do modo de seleção. */
  selected: boolean | undefined;
  onSelect: (on: boolean, range: boolean) => void;
  /** Em foco pelo teclado. */
  cursor: boolean;
  onCursor: () => void;
  /** Alguma subtarefa dela está carregada no quadro. */
  hasSubtasks: boolean;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const actions = useTaskActions();
  const tree = useTreeSummary(task, hasSubtasks);
  const title = taskTitle(task);
  const column = columnOf(task);
  const project = showProject ? projectOf(task.cwd, projects) : undefined;
  const running = task.status === "running";
  const settled = isSettled(task.status);
  const modelName = useModelName(task.agent, task.model) ?? task.model;
  const activity = currentActivity(useTaskActivity(task.id, running).data);
  const review = useTaskReview(task.id, column === "review", 30_000).data;
  const worktree = task.worktree;
  const price = costText(taskParts(task), useCostDisplay());
  const ran = duration(task, now);
  const open = () => navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
  const ActivityIcon = activity?.kind === "tool" ? WrenchIcon : activity?.kind === "thinking" ? BrainIcon : MessageSquareIcon;

  return (
    <BoardCard
      value={task.id}
      data-selected={selected ? "" : undefined}
      data-task-card={task.id}
      data-flip-id={task.id}
      data-source={task.source ? sourceKey(task.source.provider, task.source.id) : undefined}
      data-status={task.status}
      data-cursor={cursor ? "" : undefined}
      onFocus={() => {
        onCursor();
        tree.peek();
      }}
      onPointerEnter={tree.peek}
      className={cx(
        "av-enter border-line bg-bg relative flex shrink-0 cursor-grab touch-none flex-col gap-1.5 overflow-hidden rounded-lg border py-2.5 pr-2 pl-4 select-none",
        "hover:border-input data-dragging:border-dashed data-dragging:opacity-40",
        "data-selected:border-primary data-selected:bg-primary/5",
        "data-cursor:outline-primary data-cursor:outline-2 data-cursor:-outline-offset-2",
      )}
    >
      <span aria-hidden className={cx("absolute inset-y-0 left-0 w-1", COLUMN_BG[column])} />
      <div className="flex items-start gap-1">
        {selected !== undefined && (
          <Checkbox
            checked={selected}
            aria-label={t("board.selectTask", { title })}
            onCheckedChange={(checked, details) => {
              const event = details.event;
              onSelect(checked === true, !!event && "shiftKey" in event && event.shiftKey);
            }}
            className="relative z-1 mt-0.5 shrink-0"
          >
            <CheckboxIndicator>
              <CheckIcon aria-hidden />
            </CheckboxIndicator>
          </Checkbox>
        )}
        <Link
          to="/tasks/$taskId"
          params={{ taskId: task.id }}
          search={(s) => s}
          draggable={false}
          className={cx(
            "min-w-0 flex-1 text-sm font-medium no-underline after:absolute after:inset-0",
            task.role ? "truncate capitalize" : "line-clamp-2",
          )}
        >
          {title}
        </Link>
        <Menu
          onAction={(value) => {
            if (value === "open") void open();
            else if (value === "review") onReview();
            else if (value === "merge") void actions.merge(task);
            else if (value === "cancel") void actions.cancel(task);
            else if (value === "retry") void actions.retry(task);
          }}
        >
          <MenuTrigger
            aria-label={t("board.actions", { title })}
            className="text-muted-fg relative z-1 size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
          >
            <EllipsisIcon aria-hidden className="size-3.5" />
          </MenuTrigger>
          <MenuContent className="min-w-48">
            <MenuItem value="open">
              <ExternalLinkIcon aria-hidden className="size-3.5" />
              {t("board.open")}
            </MenuItem>
            {worktree && worktree.state !== "discarded" && (
              <MenuItem value="review">
                <GitBranchIcon aria-hidden className="size-3.5" />
                {t("review.open")}
              </MenuItem>
            )}
            {column === "review" && (
              <MenuItem value="merge" data-agent-confirm={t("review.mergeTitle")}>
                <GitMergeIcon aria-hidden className="size-3.5" />
                {t("review.merge")}
              </MenuItem>
            )}
            {settled ? (
              <MenuItem value="retry">
                <RotateCcwIcon aria-hidden className="size-3.5" />
                {t("task.retry")}
              </MenuItem>
            ) : (
              <MenuItem value="cancel" className="text-failed" data-agent-confirm={t("task.cancelConfirm")}>
                <SquareIcon aria-hidden className="size-3.5" />
                {t("task.cancel")}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      </div>

      {task.role && <p className="text-muted-fg line-clamp-2 text-xs leading-snug">{task.prompt}</p>}

      <TaskWorkChip task={task} className="max-w-full" />

      {!!task.labels?.length && (
        <p className="relative z-1 flex min-w-0">
          <LabelList labels={task.labels} onPick={onLabel} />
        </p>
      )}

      <WaitReason task={task} />
      <StallBadge task={task} />
      {task.status === "failed" && task.failure && (
        <span className="text-failed text-xs">{t(`failure.${task.failure}.title`)}</span>
      )}

      {task.source && (
        <p className="relative z-1 flex min-w-0 text-xs">
          <WorkItemLink source={task.source} />
        </p>
      )}

      {running && (
        <p className="text-running flex min-w-0 items-center gap-1.5 text-xs">
          <ActivityIcon aria-hidden className="size-3 shrink-0 animate-pulse motion-reduce:animate-none" />
          <span className="sr-only">{t(`board.activity.${activity?.kind ?? "starting"}`)}:</span>
          <span className="truncate font-mono" title={activity?.text}>
            {activity ? activity.text || t(`board.activity.${activity.kind}`) : t("board.activity.starting")}
          </span>
        </p>
      )}

      {isIdle(task.status) && task.summary && (
        <p
          className={cx("line-clamp-2 text-xs leading-snug", column === "failed" ? "text-failed" : "text-muted-fg")}
          title={task.summary}
        >
          {task.summary}
        </p>
      )}

      {column === "review" && review && (
        <p className="flex items-center gap-2 text-xs tabular-nums">
          <span>{t("board.files", { count: review.files.length + review.omitted })}</span>
          <span className="text-completed">+{count(review.additions)}</span>
          <span className="text-failed">−{count(review.deletions)}</span>
        </p>
      )}

      {tree.subtasks && tree.subtasks.length > 0 && <SubtaskSummary subtasks={tree.subtasks} />}
      {tree.summary && <TreeProgress summary={tree.summary} hideDone={!!tree.subtasks} />}

      <p className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs">
        <AgentChip agent={task.agent} />
        {(modelName || task.effort) && (
          <span className="truncate" title={t("board.model")}>
            {[modelName, task.effort].filter(Boolean).join(" · ")}
          </span>
        )}
        {worktree && worktree.state === "active" && (
          <span className="inline-flex min-w-0 items-center gap-1" title={t("board.worktree")}>
            <GitBranchIcon aria-hidden className="size-3 shrink-0" />
            <span className="truncate font-mono">{worktree.branch}</span>
          </span>
        )}
      </p>
      <p className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        {project && <span className="truncate">{project.name}</span>}
        {task.turns > 1 && (
          <span className="inline-flex shrink-0 items-center gap-1 tabular-nums" title={t("board.turns", { count: task.turns })}>
            <MessagesSquareIcon aria-hidden className="size-3" />
            <span className="sr-only">{t("board.turns", { count: task.turns })}</span>
            <span aria-hidden>{count(task.turns)}</span>
          </span>
        )}
        {price && <span className="shrink-0 tabular-nums">{price}</span>}
        {settled && task.started_at && (
          <span className="inline-flex shrink-0 items-center gap-1 tabular-nums" title={t("board.ranFor", { duration: ran })}>
            <TimerIcon aria-hidden className="size-3" />
            <span className="sr-only">{t("board.ranFor", { duration: ran })}</span>
            <span aria-hidden>{ran}</span>
          </span>
        )}
        <span className="ml-auto shrink-0 tabular-nums">
          {settled ? relative(task.finished_at ?? task.created_at, now) : ran}
        </span>
      </p>
    </BoardCard>
  );
}

/**
 * Resumo da árvore de delegação de uma tarefa raiz. Busca logo quando alguma subtarefa dela está
 * carregada no quadro; senão (subtarefas fora do recorte), só depois que o cartão recebe o
 * mouse ou o foco, para não pedir uma árvore por cartão. Mesma chave da `TaskTree`: o WebSocket
 * invalida as duas quando uma subtarefa muda.
 */
function useTreeSummary(task: Task, hasSubtasks: boolean) {
  const settings = useUserSettings();
  const show = settings.boardTreeCost;
  // Subtarefas fora das colunas: a mãe lista as dela.
  const grouped = !settings.boardSubtasks;
  const [peeked, setPeeked] = useState(false);
  const isRoot = !task.root_id || task.root_id === task.id;
  const query = useQuery({
    queryKey: keys.tree(task.id),
    queryFn: () => api.taskTree(task.id),
    enabled: (show || grouped) && isRoot && (hasSubtasks || peeked),
    staleTime: 30_000,
    retry: false,
  });
  const summary = useMemo(
    () => (show && isRoot && query.data ? summarizeTree(query.data, task, settings.costDisplay) : null),
    [show, isRoot, query.data, task, settings.costDisplay],
  );
  const subtasks = useMemo(
    () =>
      grouped && isRoot && query.data
        ? query.data.filter((t) => t.id !== task.id).sort((a, b) => a.created_at.localeCompare(b.created_at))
        : null,
    [grouped, isRoot, query.data, task.id],
  );
  const peek = useCallback(() => setPeeked(true), []);
  return { summary, subtasks, peek };
}
