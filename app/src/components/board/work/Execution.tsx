import { panelsAsText } from "@/lib/agent-panel-text";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { isSettled, type Task } from "@/api";
import { StallBadge } from "@/components/StallBadge";
import { QuestionBadge } from "@/components/QuestionBadge";
import { AgentChip, StatusBadge } from "@/components/StatusBadge";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { WaitReason } from "@/components/WaitReason";
import { useNow } from "@/hooks/use-now";
import { currentActivity } from "@/lib/board";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { cx } from "@/lib/cx";
import { useTask, useTaskActivity } from "@/lib/daemon";
import { duration, relative } from "@/lib/format";

function When({ task }: { task: Task }) {
  const settled = isSettled(task.status);
  const now = useNow(settled ? 60_000 : 1000);
  return <span className="text-muted-fg tabular-nums">{settled ? relative(task.finished_at ?? task.created_at, now) : duration(task, now)}</span>;
}

/** A execução atual dentro do cartão do item. O WebSocket mantém a tarefa e a atividade no cache. */
export function Execution({ id, className }: { id: string; className?: string }) {
  const { t } = useTranslation();
  const task = useTask(id).data;
  const running = task?.status === "running";
  const activity = currentActivity(useTaskActivity(id, running).data);
  const price = costText(task ? taskParts(task) : { spent: null, api: null }, useCostDisplay());
  if (!task) return null;
  const text = running
    ? activity?.text || t(`board.activity.${activity?.kind ?? "starting"}`)
    : task.status === "failed" && task.failure
      ? t(`failure.${task.failure}.title`)
      : isSettled(task.status) ? panelsAsText(task.summary ?? "") : null;
  return (
    <div className={cx("bg-muted/60 flex min-w-0 flex-col gap-1 rounded-md px-2 py-1.5 text-xs", className)}>
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
        <TaskMark task={task} metadata />
        <Link
          to="/tasks/$taskId"
          params={{ taskId: task.id }}
          draggable={false}
          title={t("boardWork.openExecution")}
          className="relative z-1 flex items-center gap-2 no-underline hover:underline"
        >
          <TaskCli task={task} />
          <StatusBadge status={task.status} />
        </Link>
        <span className="ms-auto"><When task={task} /></span>
      </div>
      <WaitReason task={task} />
      <StallBadge task={task} />
      <QuestionBadge task={task} />
      {(text || price) && (
        <p className="text-muted-fg flex min-w-0 items-center gap-2">
          {text && (
            <span className={cx("min-w-0 truncate", running && "text-running font-mono", task.status === "failed" && "text-failed")} title={text}>
              {text}
            </span>
          )}
          {price && <span className="ms-auto shrink-0 tabular-nums">{price}</span>}
        </p>
      )}
    </div>
  );
}

/** A execução coordenadora da feature, no cabeçalho da faixa. */
export function Coordinator({ id }: { id: string }) {
  const { t } = useTranslation();
  const task = useTask(id).data;
  if (!task) return null;
  return (
    <span className="flex items-center gap-2 text-xs">
      <span className="text-muted-fg">{t("boardWork.coordinator")}</span>
      <Link to="/tasks/$taskId" params={{ taskId: task.id }} title={t("boardWork.openExecution")} className="flex items-center gap-2 no-underline hover:underline">
        <AgentChip agent={task.agent} />
        <StatusBadge status={task.status} />
      </Link>
      <When task={task} />
    </span>
  );
}
