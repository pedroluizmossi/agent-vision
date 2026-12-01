import { useCallback, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type Task } from "@/api";
import { keys } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { summarizeTree } from "@/lib/task-tree";

/**
 * Resumo da árvore de delegação de uma tarefa raiz. Busca logo quando alguma subtarefa dela está
 * carregada na lista; senão (subtarefas fora do recorte), só depois que a linha recebe o
 * mouse ou o foco, para não pedir uma árvore por linha. Mesma chave da `TaskTree`: o WebSocket
 * invalida as duas quando uma subtarefa muda.
 */
export function useTreeSummary(task: Task, hasSubtasks: boolean) {
  const settings = useUserSettings();
  const show = settings.boardTreeCost;
  // Subtarefas fora da lista: a mãe mostra as dela.
  const grouped = !settings.boardSubtasks;
  const [peeked, setPeeked] = useState(false);
  const isRoot = !task.root_id || task.root_id === task.id;
  const query = useQuery({
    queryKey: keys.tree(task.id),
    queryFn: () => api.taskTree(task.id),
    enabled: (show || grouped) && isRoot && (hasSubtasks || peeked),
    staleTime: 30_000,
    retry: false,
  });
  const summary = useMemo(
    () => (show && isRoot && query.data ? summarizeTree(query.data, task, settings.costDisplay) : null),
    [show, isRoot, query.data, task, settings.costDisplay],
  );
  const subtasks = useMemo(
    () =>
      grouped && isRoot && query.data
        ? query.data.filter((t) => t.id !== task.id).sort((a, b) => a.created_at.localeCompare(b.created_at))
        : null,
    [grouped, isRoot, query.data, task.id],
  );
  const peek = useCallback(() => setPeeked(true), []);
  return { summary, subtasks, peek };
}
