import type { PlannedWorkItem, PlannedWorkKind, PlannedWorkStatus, Task } from "@/bindings/core";
import { taskParts, type CostParts } from "@/lib/cost";
import { normalizePrompt } from "@/lib/duplicate-prompt";
import { runSeconds } from "@/lib/task-table";

export interface WorkItemInsightDraft {
  kind: PlannedWorkKind;
  title: string;
  criteria: string;
  dependencies: readonly string[];
  children: readonly Pick<PlannedWorkItem, "kind" | "title">[];
}

export type WorkItemInsightBacklogEntry = Pick<PlannedWorkItem,
  "id" | "title" | "kind" | "status" | "parent_id" | "dependencies" | "execution_id">;

interface WorkItemInsightExecutions {
  byId: ReadonlyMap<string, Task>;
  /** Instante em ms usado para execuções ainda em andamento. */
  now: number;
  /** `byId` tem a lista inteira: vínculo não encontrado é de execução apagada ou de chat. */
  complete: boolean;
}

export interface WorkItemInsightsInput {
  draft: WorkItemInsightDraft;
  backlog: readonly WorkItemInsightBacklogEntry[];
  itemId?: string;
  executions?: WorkItemInsightExecutions;
}

export type InsightItemRef = Pick<PlannedWorkItem, "id" | "title">;
export type InsightStatusCounts = Partial<Record<PlannedWorkStatus, number>>;

interface RunsInsight {
  kind: "runs";
  /** Soma dos valores conhecidos; cada parte é `null` quando nenhuma execução a tem. */
  cost: CostParts;
  durationMs: number | null;
  count: number;
  /** Execuções vinculadas fora da lista ainda incompleta; com alguma, os totais são parciais. */
  missing: number;
}

export type WorkItemInsight =
  | { kind: "missing_criteria" }
  | { kind: "missing_children"; childKind: "task" | "feature" }
  | { kind: "dependents"; items: InsightItemRef[] }
  | { kind: "pending_dependencies"; items: (InsightItemRef & { status: PlannedWorkStatus })[] }
  | { kind: "children_progress"; children: InsightStatusCounts; grandchildren: InsightStatusCounts }
  | { kind: "possible_duplicates"; items: InsightItemRef[] }
  | RunsInsight;

const STOP_WORDS = new Set([
  "o", "a", "os", "as", "um", "uma", "de", "do", "da", "dos", "das", "em", "no", "na",
  "nos", "nas", "por", "para", "com", "sem", "e", "ou", "que", "pelo", "pela", "pelos", "pelas",
  "an", "the", "to", "of", "in", "on", "at", "by", "from", "for", "with", "without",
  "and", "or", "nor", "but", "into",
]);

function titleWords(title: string): Set<string> {
  const words = normalizePrompt(title).match(/[\p{L}\p{N}]+/gu) ?? [];
  return new Set(words.filter((word) => !STOP_WORDS.has(word)));
}

// Compara palavras distintas, sem acentos, diferenças de caixa, pontuação ou conectivos em
// português e inglês. Conjuntos não vazios iguais coincidem.
// Senão, o menor precisa ter pelo menos duas palavras e compartilhar 80% ou mais com o maior.
function similarTitles(a: Set<string>, b: Set<string>): boolean {
  const [shorter, longer] = a.size <= b.size ? [a, b] : [b, a];
  if (shorter.size === 0) return false;
  let shared = 0;
  for (const word of shorter) {
    if (longer.has(word)) shared += 1;
  }
  return shared === longer.size || (shorter.size >= 2 && shared / shorter.size >= 0.8);
}

function addKnown(total: number | null, value: number | null | undefined): number | null {
  return value == null ? total : (total ?? 0) + value;
}

function executionTotals(
  backlog: readonly WorkItemInsightBacklogEntry[],
  itemId: string,
  includeDescendants: boolean,
  { byId, now, complete }: WorkItemInsightExecutions,
): RunsInsight | undefined {
  const itemsById = new Map<string, WorkItemInsightBacklogEntry>();
  const childrenByParent = new Map<string, string[]>();
  for (const item of backlog) {
    itemsById.set(item.id, item);
    if (!includeDescendants || item.parent_id === null) continue;
    const children = childrenByParent.get(item.parent_id);
    if (children) children.push(item.id);
    else childrenByParent.set(item.parent_id, [item.id]);
  }

  const pending = [itemId];
  const visited = new Set<string>();
  const counted = new Set<string>();
  const unloaded = new Set<string>();
  const cost = { spent: null as number | null, api: null as number | null, estimated: false };
  let durationMs: number | null = null;
  for (const id of pending) {
    if (visited.has(id)) continue;
    visited.add(id);
    for (const childId of childrenByParent.get(id) ?? []) pending.push(childId);

    const executionId = itemsById.get(id)?.execution_id;
    if (executionId == null || counted.has(executionId)) continue;
    const task = byId.get(executionId);
    if (!task) {
      unloaded.add(executionId);
      continue;
    }
    counted.add(executionId);
    const { spent, api, estimated } = taskParts(task);
    cost.spent = addKnown(cost.spent, spent);
    cost.api = addKnown(cost.api, api);
    // Só o gasto conhecido e estimado torna a soma aproximada.
    if (estimated && (spent ?? 0) > 0) cost.estimated = true;
    const seconds = runSeconds(task, now);
    durationMs = addKnown(durationMs, seconds === null ? null : Math.round(seconds * 1000));
  }
  const missing = complete ? 0 : unloaded.size;
  if (counted.size > 0 || missing > 0) return { kind: "runs", cost, durationMs, count: counted.size, missing };
}

function countByStatus(items: readonly WorkItemInsightBacklogEntry[]): InsightStatusCounts {
  const counts: InsightStatusCounts = {};
  for (const { status } of items) {
    counts[status] = (counts[status] ?? 0) + 1;
  }
  return counts;
}

export function workItemInsights({ draft, backlog, itemId, executions }: WorkItemInsightsInput): WorkItemInsight[] {
  const insights: WorkItemInsight[] = [];
  if (!draft.criteria.trim()) insights.push({ kind: "missing_criteria" });

  const otherItems = backlog.filter((item) => item.id !== itemId);
  if (draft.kind === "task") {
    const tasks = otherItems.filter((item) => item.kind === "task");
    const dependents = itemId === undefined ? [] : tasks.filter((item) => item.dependencies.includes(itemId));
    if (dependents.length > 0) {
      insights.push({ kind: "dependents", items: dependents.map(({ id, title }) => ({ id, title })) });
    }

    const dependencyIds = new Set(draft.dependencies);
    const pending = tasks.filter((item) => dependencyIds.has(item.id) && item.status !== "accepted");
    if (pending.length > 0) {
      insights.push({ kind: "pending_dependencies", items: pending.map(({ id, title, status }) => ({ id, title, status })) });
    }
  } else {
    const childKind = draft.kind === "epic" ? "feature" : "task";
    const children = otherItems.filter((item) => item.parent_id === itemId && item.kind === childKind);
    if (children.length === 0 && !draft.children.some((child) => child.kind === childKind && child.title.trim())) {
      insights.push({ kind: "missing_children", childKind });
    }

    // O andamento usa o status dos itens já salvos no backlog.
    if (children.length > 0) {
      const childIds = new Set(children.map((item) => item.id));
      const grandchildren = otherItems.filter((item) => item.parent_id !== null && childIds.has(item.parent_id));
      insights.push({ kind: "children_progress", children: countByStatus(children), grandchildren: countByStatus(grandchildren) });
    }
  }

  const words = titleWords(draft.title);
  if (words.size > 0) {
    const duplicates = otherItems.filter((item) => item.kind === draft.kind && similarTitles(words, titleWords(item.title)));
    if (duplicates.length > 0) {
      insights.push({ kind: "possible_duplicates", items: duplicates.map(({ id, title }) => ({ id, title })) });
    }
  }

  if (itemId !== undefined && executions) {
    const runs = executionTotals(backlog, itemId, draft.kind !== "task", executions);
    if (runs) insights.push(runs);
  }

  return insights;
}
