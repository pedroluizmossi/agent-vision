import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { Task } from "@/api";
import { useCancelTask, useMergeWorktree, useRetryTask } from "@/lib/daemon";

/** Cancelar, reenviar e mesclar com os avisos de sucesso e erro, para as telas que listam tarefas. */
export function useTaskActions() {
  const { t } = useTranslation();
  const cancel = useCancelTask();
  const retry = useRetryTask();
  const merge = useMergeWorktree();
  return {
    cancel: (task: Task) =>
      cancel.mutateAsync(task.id).then(
        () => void toast(t("board.cancelled")),
        (e: Error) => void toast.error(t("task.cancelError"), { description: e.message }),
      ),
    retry: (task: Task) =>
      retry.mutateAsync(task.id).then(
        () => void toast.success(t("home.retried")),
        (e: Error) => void toast.error(t("task.retryError"), { description: e.message }),
      ),
    merge: (task: Task) =>
      merge.mutateAsync(task.id).then(
        () => void toast.success(t("board.merged", { title: taskTitle(task) })),
        (e: Error) => void toast.error(t("review.mergeError"), { description: e.message }),
      ),
  };
}

export const taskTitle = (task: Task) => task.role || task.prompt;
