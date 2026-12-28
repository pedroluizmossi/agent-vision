// Filtros da lista de tarefas da barra lateral.

import { activeCount, isSettled, type Task, type TaskCounts, type TaskStatus } from "@/api";
import type { Filter } from "@/router-search";

/** Filtros da lateral guardados em `av.sidebar`, somados ao filtro de estado da URL. */
export type TaskListFilter = { pinnedOnly?: boolean; label?: string | null };

/** O que espera uma ação do usuário, nas tarefas principais. */
const YOUR_TURN: ReadonlySet<TaskStatus> = new Set(["review", "blocked", "failed"]);

const FILTER_TEST: Record<Filter, (task: Task) => boolean> = {
  active: (t) => !isSettled(t.status),
  yours: (t) => !t.parent_id && YOUR_TURN.has(t.status),
  all: () => true,
  failed: (t) => t.status === "failed",
};

export function applyFilter(tasks: Task[], filter: Filter, { pinnedOnly, label }: TaskListFilter = {}): Task[] {
  return tasks.filter((t) =>
    FILTER_TEST[filter](t) &&
    (!pinnedOnly || !!t.pinned) &&
    (!label || !!t.labels?.includes(label)),
  );
}

export function isFiltered(filter: Filter, { pinnedOnly, label }: TaskListFilter = {}): boolean {
  return filter !== "all" || !!pinnedOnly || !!label;
}

export function filterCount(counts: TaskCounts | undefined, filter: Filter, roots = false): number | undefined {
  if (!counts) return undefined;
  // Só as contagens das principais servem: com as subtarefas junto, não há como separar.
  if (filter === "yours") return roots ? counts.review + counts.blocked + counts.failed : undefined;
  if (filter === "active") return activeCount(counts);
  if (filter === "failed") return counts.failed;
  return Object.values(counts).reduce((sum, n) => sum + n, 0);
}
