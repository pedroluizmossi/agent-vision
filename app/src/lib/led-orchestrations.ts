// As orquestrações que uma conversa do Assistente iniciou (ADR 0076): as subtarefas dela que coordenam um item. O estado
// vem do daemon (o item e a tarefa); aqui só se junta o que a conversa mostra, para ela não parecer encerrada nem sem
// mudanças enquanto o trabalho está nas filhas.
import { useQueries } from "@tanstack/react-query";
import { api, type PlannedWorkItem, type Task } from "@/api";
import { isAssistantConversation } from "@/lib/assistant";
import { isStartUnknown } from "@/lib/daemon";
import { keys } from "@/lib/daemon/cache";
import { useWorkOverview } from "@/lib/planned-work";

export interface LedOrchestration {
  task: Task;
  title: string;
  /** O objetivo ainda não foi aceito nem a coordenação cancelada. */
  open: boolean;
}

/** As orquestrações iniciadas pela conversa `task`, na ordem em que abriram. `tree` é a árvore dela. */
export function ledOrchestrations(task: Task, tree: readonly Task[], items: readonly PlannedWorkItem[]): LedOrchestration[] {
  if (!isAssistantConversation(task)) return [];
  return tree.filter((other) => other.parent_id === task.id).flatMap((child) => {
    const item = items.find((one) => one.kind !== "task" && one.execution_id === child.id);
    return item ? [{ task: child, title: item.title, open: item.status !== "accepted" && child.status !== "cancelled" && !child.closed_at }] : [];
  });
}

export function useLedOrchestrations(task: Task, tree: readonly Task[]): LedOrchestration[] {
  const overview = useWorkOverview(isAssistantConversation(task));
  return ledOrchestrations(task, tree, overview.data?.items ?? []);
}

/** O diff da worktree de cada orquestração; `null` em quem não tem um para mostrar. */
export function useLedChanges(led: readonly LedOrchestration[]) {
  const reviews = useQueries({
    queries: led.map(({ task }) => ({
      queryKey: keys.review(task.id),
      queryFn: () => api.taskReview(task.id),
      enabled: !!task.worktree && task.worktree.state !== "discarded",
      staleTime: 15_000,
      refetchInterval: task.worktree?.state === "active" ? 30_000 : false as const,
      retry: false,
    })),
  });
  return led.map((one, i) => {
    const { data, error } = reviews[i]!;
    return { ...one, review: data && !isStartUnknown(error) ? data : null };
  });
}
