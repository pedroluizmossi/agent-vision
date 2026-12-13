import { targetAction } from "@/lib/context-menus/registry";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { MenuTrigger } from "@ui-sdk/react/menu";
import { EllipsisIcon } from "lucide-react";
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
  const action = targetAction({
    kind: "task", task, open, retry: () => onAction("retry", task),
    merge: () => onAction("merge", task), cancel: () => onAction("cancel", task),
  }, main);
  return (
    <>
      <Button
        aria-label={t("executions.actionOn", { action: label, title })}
        {...action.button}
        className="h-6 min-h-0 px-2 text-xs"
      >
        {label}
      </Button>
      <MenuTrigger
        aria-label={t("board.actions", { title })}
        className="text-muted-fg size-6 min-h-0 shrink-0 border-transparent bg-transparent p-0 shadow-none"
      >
        <EllipsisIcon aria-hidden className="size-3.5" />
      </MenuTrigger>
    </>
  );
}
