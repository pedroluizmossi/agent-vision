import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { EllipsisIcon, ExternalLinkIcon, GitBranchIcon, GitMergeIcon, RotateCcwIcon, SquareIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { taskTitle } from "@/lib/task-actions";
import { taskSearch } from "./list-view";

export type RowAction = "review" | "merge" | "cancel" | "retry";

/** A ação principal do estado, à vista, e o menu com todas. */
export function RowActions({ task, onAction }: { task: Task; onAction: (action: RowAction, task: Task) => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const title = taskTitle(task);
  const settled = isSettled(task.status);
  const reviewing = task.status === "review";
  const open = () => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: taskSearch });
  const main = !settled ? "cancel" : reviewing ? "merge" : task.status === "completed" ? "open" : "retry";
  const label = { cancel: t("task.cancel"), merge: t("review.merge"), open: t("board.open"), retry: t("executions.retry") }[main];
  const confirm = main === "cancel" ? t("task.cancelConfirm") : main === "merge" ? t("review.mergeTitle") : undefined;
  return (
    <>
      <Button
        aria-label={t("executions.actionOn", { action: label, title })}
        data-agent-confirm={confirm}
        onClick={() => (main === "open" ? open() : onAction(main, task))}
        className="h-6 min-h-0 px-2 text-xs"
      >
        {label}
      </Button>
      <Menu
        onAction={(value) => {
          if (value === "open") open();
          else if (value === "review" || value === "merge" || value === "cancel" || value === "retry") onAction(value, task);
        }}
      >
        <MenuTrigger
          aria-label={t("board.actions", { title })}
          className="text-muted-fg size-6 min-h-0 shrink-0 border-transparent bg-transparent p-0 shadow-none"
        >
          <EllipsisIcon aria-hidden className="size-3.5" />
        </MenuTrigger>
        <MenuContent className="min-w-48">
          <MenuItem value="open">
            <ExternalLinkIcon aria-hidden className="size-3.5" />
            {t("board.open")}
          </MenuItem>
          {task.worktree && task.worktree.state !== "discarded" && (
            <MenuItem value="review">
              <GitBranchIcon aria-hidden className="size-3.5" />
              {t("review.open")}
            </MenuItem>
          )}
          {reviewing && (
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
    </>
  );
}
