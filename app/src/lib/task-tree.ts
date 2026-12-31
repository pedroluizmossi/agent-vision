import { isSettled, succeeded, type Delivery, type DeliveryReason, type Task, type TaskStatus } from "@/api";
import { taskCost, type CostDisplay } from "@/lib/cost";

export interface TaskTreeNode {
  task: Task;
  children: TaskTreeNode[];
  /** Custo do nó somado ao de todos abaixo dele; `null` quando ninguém no ramo informou custo. */
  branchCost: number | null;
  /** Quantas tarefas o ramo tem, contando o próprio nó. */
  size: number;
}

export type StatusCounts = Record<TaskStatus, number>;

const emptyCounts = (): StatusCounts =>
  ({ queued: 0, running: 0, waiting: 0, blocked: 0, review: 0, completed: 0, failed: 0, cancelled: 0 });

/**
 * Estado de um grupo de subtarefas visto de fora: rodando se alguma roda ou está na fila, senão com
 * entrega retida ou aguardando se alguma não acabou, senão falhou se alguma falhou, senão para revisar
 * ou concluído se todas acabaram bem; o resto é cancelado.
 */
export function aggregateStatus(tasks: readonly Task[]): TaskStatus | null {
  if (tasks.length === 0) return null;
  if (tasks.some((t) => t.status === "running" || t.status === "queued")) return "running";
  const held = tasks.filter((t) => !isSettled(t.status));
  if (held.length > 0) return held.some((t) => t.status === "blocked") ? "blocked" : "waiting";
  if (tasks.some((t) => t.status === "failed")) return "failed";
  if (!tasks.every((t) => succeeded(t.status))) return "cancelled";
  return tasks.some((t) => t.status === "review") ? "review" : "completed";
}

/** Uma tarefa principal na lista e as subtarefas da árvore dela que estão na mesma lista. */
export interface NestedTask {
  task: Task;
  subtasks: Task[];
}

/**
 * Põe cada subtarefa dentro da raiz da árvore dela (ou, se a raiz não está na lista, do ancestral mais
 * alto que está), na ordem da lista. A subtarefa cujos ancestrais não estão na lista continua no nível de cima.
 */
export function nestSubtasks(tasks: readonly Task[]): NestedTask[] {
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const owner = (t: Task) => {
    if (t.root_id && t.root_id !== t.id && byId.has(t.root_id)) return t.root_id;
    let top = t;
    for (let up = t.parent_id && byId.get(t.parent_id); up; up = up.parent_id && byId.get(up.parent_id)) top = up;
    return top === t ? null : top.id;
  };
  const above: Task[] = [];
  const byOwner = new Map<string, Task[]>();
  for (const task of tasks) {
    const key = owner(task);
    const list = key && byOwner.get(key);
    if (!key) above.push(task);
    else if (list) list.push(task);
    else byOwner.set(key, [task]);
  }
  return above.map((task) => ({ task, subtasks: byOwner.get(task.id) ?? [] }));
}

/**
 * Monta a árvore de delegação a que `current` pertence a partir da lista plana de
 * `GET /tasks/{id}/tree`. A versão de `current` vence a da lista, que pode chegar atrasada.
 * Tarefas cujo pai não veio na lista ficam penduradas na raiz, para não sumirem.
 */
export function buildTaskTree(tasks: Task[], current: Task, mode: CostDisplay = "equivalent"): TaskTreeNode {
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
    let branchCost = taskCost(task, mode);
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
  const counts: StatusCounts = emptyCounts();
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

/** O que o cartão do quadro mostra da árvore de uma tarefa raiz. */
export interface TreeSummary {
  /** Custo da raiz somado ao das subtarefas; `null` quando ninguém informou custo. */
  cost: number | null;
  /** Subtarefas, sem contar a raiz. */
  total: number;
  done: number;
  /** Estados só das subtarefas. */
  counts: StatusCounts;
}

/**
 * Resume a árvore de `root` a partir da lista de `GET /tasks/{id}/tree`. `null` quando a
 * tarefa não é raiz ou ainda não delegou nada: o cartão não mostra a linha.
 */
export function summarizeTree(tasks: Task[], root: Task, mode: CostDisplay = "equivalent"): TreeSummary | null {
  if (root.root_id && root.root_id !== root.id) return null;
  const tree = buildTaskTree(tasks, root, mode);
  if (tree.children.length === 0) return null;
  const counts: StatusCounts = emptyCounts();
  for (const child of tree.children) {
    const sub = countStatuses(child);
    for (const status of Object.keys(counts) as (keyof StatusCounts)[]) counts[status] += sub[status];
  }
  return { cost: tree.branchCost, total: tree.size - 1, done: counts.review + counts.completed, counts };
}

/** Andamento das subtarefas diretas de uma tarefa. */
export interface ChildProgress {
  total: number;
  /** As que já acabaram, bem ou mal: é o que o pai espera. */
  settled: number;
  running: number;
  queued: number;
}

/** O andamento por tarefa mãe, a partir das tarefas já carregadas. */
export function childProgress(tasks: readonly Task[]): Map<string, ChildProgress> {
  const out = new Map<string, ChildProgress>();
  for (const task of tasks) {
    if (!task.parent_id) continue;
    let entry = out.get(task.parent_id);
    if (!entry) out.set(task.parent_id, (entry = { total: 0, settled: 0, running: 0, queued: 0 }));
    entry.total++;
    if (isSettled(task.status)) entry.settled++;
    else if (task.status === "queued") entry.queued++;
    else if (task.status === "running") entry.running++;
  }
  return out;
}

/** Tempo da árvore em ms: do primeiro início ao último fim, ou até agora se algo ainda não acabou. */
export function treeMs(tasks: readonly Task[], now: number): number | null {
  const starts = tasks.flatMap((t) => (t.started_at ? [Date.parse(t.started_at)] : []));
  if (starts.length === 0) return null;
  const ends = tasks.flatMap((t) => (t.finished_at ? [Date.parse(t.finished_at)] : []));
  const end = ends.length === 0 || tasks.some((t) => !isSettled(t.status)) ? now : Math.max(...ends);
  return Math.max(0, end - Math.min(...starts));
}

const OPEN_DELIVERY: ReadonlySet<Delivery["state"]> = new Set(["pending", "ready", "sending", "held"]);

/** Entregas que ainda não chegaram a quem as espera. */
export const openDeliveries = (list: readonly Pick<Delivery, "state">[]) =>
  list.filter((delivery) => OPEN_DELIVERY.has(delivery.state)).length;

const DELIVERY_REASON_KEY: Record<DeliveryReason, string | null> = {
  parent_failed: "task.held.parent_failed",
  parent_cancelled: "task.held.parent_cancelled",
  no_session: "task.held.no_session",
  worktree_closed: "task.held.worktree_closed",
  cli_missing: "task.held.cli_missing",
  child_deleted: "task.held.child_deleted",
  superseded: "task.held.superseded",
  stopped_together: "task.held.stopped_together",
  cancelled_by_parent: "task.held.cancelled_by_parent",
  other: null,
};

/** Texto do motivo da entrega; `null` quando só o texto do daemon o explica (`other` ou sem código). */
export const deliveryReasonKey = ({ reason_code }: Pick<Delivery, "reason_code">): string | null =>
  (reason_code && DELIVERY_REASON_KEY[reason_code]) ?? null;

/** Tudo o que foi delegado abaixo de `id`, em qualquer nível. */
export function descendants(tree: Task[], id: string): Task[] {
  const direct = tree.filter((task) => task.parent_id === id);
  return direct.flatMap((task) => [task, ...descendants(tree, task.id)]);
}
