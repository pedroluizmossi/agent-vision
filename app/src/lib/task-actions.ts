import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { api, type Task } from "@/api";
import { bulkSummary, bulkTargets, canMessage, runBulk, type BulkAction, type BulkResult } from "@/lib/bulk";
import { itemTitle } from "@/lib/task-name";
import { useCancelTask, useDeleteTask, useMergeWorktree, useRetryTask } from "@/lib/daemon";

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

/**
 * Uma ação em várias tarefas de uma vez: só nas que ela se aplica, com pouca concorrência e
 * um único aviso no fim com o resumo, em vez de um por tarefa.
 */
export function useBulkActions() {
  const { t } = useTranslation();
  const cancel = useCancelTask();
  const retry = useRetryTask();
  const merge = useMergeWorktree();
  const remove = useDeleteTask();
  const mutations = { cancel, retry, merge, delete: remove } satisfies Record<BulkAction, unknown>;
  return async (action: BulkAction, tasks: Task[]): Promise<BulkResult> => {
    const mutation = mutations[action];
    const result = await runBulk(bulkTargets(action, tasks), (task) => mutation.mutateAsync(task.id));
    const message = bulkSummary(action, result)
      .map((part) => t(part.key, { count: part.count }))
      .join(", ");
    const first = result.failed[0];
    if (first) toast.error(message, { description: `${taskTitle(first.task)}: ${first.error.message}` });
    else toast.success(message);
    return result;
  };
}

/** Manda a mesma mensagem para várias tarefas paradas, continuando a conversa de cada uma. */
export function useBulkMessage() {
  const { t } = useTranslation();
  return async (text: string, tasks: Task[]): Promise<BulkResult> => {
    const result = await runBulk(tasks.filter(canMessage), (task) => api.sendMessage(task.id, text));
    const parts = [
      ...(result.done.length > 0 || result.failed.length === 0 ? [t("board.bulk.done.message", { count: result.done.length })] : []),
      ...(result.failed.length > 0 ? [t("board.bulk.failed", { count: result.failed.length })] : []),
    ].join(", ");
    const first = result.failed[0];
    if (first) toast.error(parts, { description: `${taskTitle(first.task)}: ${first.error.message}` });
    else toast.success(parts);
    return result;
  };
}

export const taskTitle = (task: Task) => itemTitle(task) || task.role || task.prompt;
