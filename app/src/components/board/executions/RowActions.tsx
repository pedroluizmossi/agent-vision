import { useTranslation } from "react-i18next";
import { MenuTrigger } from "@ui-sdk/react/menu";
import { EllipsisIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { taskTitle } from "@/lib/task-actions";
import { ActionButton } from "@/components/ActionButton";

/** A ação principal do estado, à vista, e o menu com todas. */
export function RowActions({ task }: { task: Task }) {
  const { t } = useTranslation();
  const title = taskTitle(task);
  const settled = isSettled(task.status);
  const reviewing = task.status === "review";
  const main = !settled ? "cancel" : reviewing ? "merge" : task.status === "completed" ? "open" : "retry";
  const label = { cancel: t("task.cancel"), merge: t("review.merge"), open: t("board.open"), retry: t("executions.retry") }[main];
  return (
    <>
      <ActionButton id={`task.${main}`} target={{ kind: "task", task }} className="h-6 min-h-0 px-2 text-xs"
        aria-label={t("executions.actionOn", { action: label, title })}>
        {label}
      </ActionButton>
      <MenuTrigger
        aria-label={t("board.actions", { title })}
        className="text-muted-fg size-6 min-h-0 shrink-0 border-transparent bg-transparent p-0 shadow-none"
      >
        <EllipsisIcon aria-hidden className="size-3.5" />
      </MenuTrigger>
    </>
  );
}
