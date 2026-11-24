import type { Task, TaskStatus } from "@/api";

export interface TaskTreeNode {
  task: Task;
  children: TaskTreeNode[];
  /** Custo do nó somado ao de todos abaixo dele; `null` quando ninguém no ramo informou custo. */
  branchCost: number | null;
  /** Quantas tarefas o ramo tem, contando o próprio nó. */
  size: number;
}

export type StatusCounts = Record<TaskStatus, number>;

/**
 * Monta a árvore de delegação a que `current` pertence a partir da lista plana de
 * `GET /tasks/{id}/tree`. A versão de `current` vence a da lista, que pode chegar atrasada.
 * Tarefas cujo pai não veio na lista ficam penduradas na raiz, para não sumirem.
 */
export function buildTaskTree(tasks: Task[], current: Task): TaskTreeNode {
  const byId = new Map<string, Task>();
  for (const task of tasks) byId.set(task.id, task);
  byId.set(current.id, current);

  const rootId = current.root_id ?? current.id;
  const root = byId.get(rootId) ?? current;

  const children = new Map<string, Task[]>();
  for (const task of byId.values()) {
    if (task.id === root.id) continue;
    const parent = task.parent_id && byId.has(task.parent_id) ? task.parent_id : root.id;
    const list = children.get(parent) ?? [];
    list.push(task);
    children.set(parent, list);
  }

  const seen = new Set<string>();
  const build = (task: Task): TaskTreeNode => {
    seen.add(task.id);
    const kids = (children.get(task.id) ?? [])
      .filter((child) => !seen.has(child.id))
      .sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id))
      .map(build);
    let branchCost = task.cost_usd;
    let size = 1;
    for (const kid of kids) {
      size += kid.size;
      if (kid.branchCost != null) branchCost = (branchCost ?? 0) + kid.branchCost;
    }
    return { task, children: kids, branchCost, size };
  };
  return build(root);
}

export function countStatuses(node: TaskTreeNode): StatusCounts {
  const counts: StatusCounts = { queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0 };
  const visit = (n: TaskTreeNode) => {
    counts[n.task.status] += 1;
    n.children.forEach(visit);
  };
  visit(node);
  return counts;
}

/** Valores dos nós com filhos, para começar com a árvore inteira aberta. */
export function branchIds(node: TaskTreeNode): string[] {
  if (node.children.length === 0) return [];
  return [node.task.id, ...node.children.flatMap(branchIds)];
}
