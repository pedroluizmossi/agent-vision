import { panelsAsText } from "@/lib/agent-panel-text";
import { useTranslation } from "react-i18next";
import { BrainIcon, MessageSquareIcon, WrenchIcon } from "lucide-react";
import { isIdle, type TaskSummary } from "@/api";
import { currentActivity } from "@/lib/board";
import { cx } from "@/lib/cx";
import { useTaskActivity, useTaskReview } from "@/lib/daemon";
import { count } from "@/lib/format";
import { StallBadge } from "@/components/StallBadge";
import { QuestionBadge } from "@/components/QuestionBadge";
import { WaitReason } from "@/components/WaitReason";

const ACTIVITY_ICON = { tool: WrenchIcon, thinking: BrainIcon, message: MessageSquareIcon } as const;

/** O que a execução faz agora, ou em que deu: separado da linha para só ele reagir a cada evento. */
export function RowNow({ task, compact = false }: { task: TaskSummary; compact?: boolean }) {
  const { t } = useTranslation();
  const running = task.status === "running" && !(compact && task.waiting === "permission");
  const reviewing = task.status === "review";
  const activity = currentActivity(useTaskActivity(task.id, running).data);
  const review = useTaskReview(task.id, reviewing, 30_000).data;
  const Icon = ACTIVITY_ICON[activity?.kind ?? "message"];
  return (
    <div className="flex min-w-0 flex-col gap-0.5 text-xs">
      <WaitReason task={task} />
      {running && (
        <p className="text-running flex min-w-0 items-center gap-1.5">
          <Icon aria-hidden className="size-3 shrink-0 animate-pulse motion-reduce:animate-none" />
          <span className="sr-only">{t(`board.activity.${activity?.kind ?? "starting"}`)}:</span>
          <span className="truncate font-mono" title={activity?.text}>
            {activity ? activity.text || t(`board.activity.${activity.kind}`) : t("board.activity.starting")}
          </span>
        </p>
      )}
      <StallBadge task={task} />
      <QuestionBadge task={task} />
      {task.status === "failed" && task.failure && (
        <span className="text-failed truncate">{t(`failure.${task.failure}.title`)}</span>
      )}
      {reviewing && review && (
        <p className="flex items-center gap-2 tabular-nums">
          <span>{t("board.files", { count: review.files.length + review.omitted })}</span>
          <span className="text-completed">+{count(review.additions)}</span>
          <span className="text-failed">−{count(review.deletions)}</span>
        </p>
      )}
      {!compact && isIdle(task.status) && task.summary && (
        <p className={cx("truncate", task.status === "failed" ? "text-failed" : "text-muted-fg")} title={panelsAsText(task.summary)}>
          {panelsAsText(task.summary)}
        </p>
      )}
    </div>
  );
}
