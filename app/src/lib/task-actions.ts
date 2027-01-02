import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { api, type Task } from "@/api";
import { bulkSummary, bulkTargets, canMessage, runBulk, type BulkAction, type BulkResult } from "@/lib/bulk";
import { refreshTaskCommands } from "@/lib/command-results";
import { itemTitle, taskRequest } from "@/lib/task-name";
import { useCancelTask, useDeleteTask, useMergeWorktree, useRetryTask } from "@/lib/daemon";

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
    if (first) toast.error(message, { description: `${taskTitle(first.task).split("\n", 1)[0]}: ${first.error.message}` });
    else toast.success(message);
    return result;
  };
}

/** Manda a mesma mensagem para várias tarefas paradas, continuando a conversa de cada uma. */
export function useBulkMessage() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  return async (text: string, tasks: Task[]): Promise<BulkResult> => {
    const result = await runBulk(tasks.filter(canMessage), async (task) => {
      await api.sendMessage(task.id, text);
      void refreshTaskCommands(qc, task.id);
    });
    const parts = [
      ...(result.done.length > 0 || result.failed.length === 0 ? [t("board.bulk.done.message", { count: result.done.length })] : []),
      ...(result.failed.length > 0 ? [t("board.bulk.failed", { count: result.failed.length })] : []),
    ].join(", ");
    const first = result.failed[0];
    if (first) toast.error(parts, { description: `${taskTitle(first.task).split("\n", 1)[0]}: ${first.error.message}` });
    else toast.success(parts);
    return result;
  };
}

/** O nome que o usuário deu vale primeiro; sem ele, o do item, a função ou o pedido. */
export const taskTitle = (task: Pick<Task, "source" | "parent_id" | "role" | "prompt" | "parts" | "title">) =>
  task.title?.trim() || itemTitle(task) || task.role || taskRequest(task);
