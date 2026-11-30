import { useTranslation } from "react-i18next";
import { NetworkIcon } from "lucide-react";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import type { TreeSummary } from "@/lib/task-tree";
import { cost } from "@/lib/format";

export function TreeProgress({ summary, hideDone = false }: { summary: TreeSummary; hideDone?: boolean }) {
  const { t } = useTranslation();
  const total = cost(summary.cost);
  const { queued, running, waiting, blocked, review, completed, failed, cancelled } = summary.counts;
  const done = t("board.tree.done", { count: summary.total, done: summary.done });
  return (
    <div className="flex flex-col gap-1">
      <Tooltip>
        <TooltipTrigger
          render={<button type="button" />}
          className="text-muted-fg relative z-1 flex min-w-0 cursor-default items-center gap-1.5 self-start text-xs tabular-nums"
        >
          <NetworkIcon aria-hidden className="size-3 shrink-0" />
          {total && <span className="shrink-0">{t("board.tree.cost", { cost: total })}</span>}
          {total && !hideDone && <span aria-hidden>·</span>}
          {hideDone ? <span className="sr-only">{done}</span> : <span className="truncate">{done}</span>}
        </TooltipTrigger>
        <TooltipContent>
          {[
            queued > 0 && t("board.tree.queued", { queued }),
            waiting > 0 && t("board.tree.waiting", { waiting }),
            blocked > 0 && t("board.tree.blocked", { blocked }),
            review > 0 && t("board.tree.review", { review }),
            t("board.tree.counts", { running, completed, failed, cancelled }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </TooltipContent>
      </Tooltip>
      <Progress value={summary.done} max={summary.total} aria-label={t("board.tree.progress")}>
        <ProgressTrack className="bg-muted h-1 overflow-hidden rounded-pill">
          <ProgressIndicator className="bg-completed h-full rounded-pill" />
        </ProgressTrack>
      </Progress>
    </div>
  );
}
