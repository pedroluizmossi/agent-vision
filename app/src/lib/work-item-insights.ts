import type { PlannedWorkItem, PlannedWorkKind, PlannedWorkStatus } from "@/bindings/core";

export interface WorkItemInsightDraft {
  kind: PlannedWorkKind;
  title: string;
  criteria: string;
  dependencies: readonly string[];
  children: readonly { kind: PlannedWorkKind }[];
}

export type WorkItemInsightBacklogEntry = Pick<PlannedWorkItem,
  "id" | "title" | "kind" | "status" | "parent_id" | "dependencies">;

export interface WorkItemInsightsInput {
  draft: WorkItemInsightDraft;
  backlog: readonly WorkItemInsightBacklogEntry[];
  itemId?: string;
}

export type InsightItemRef = Pick<PlannedWorkItem, "id" | "title">;
export type InsightStatusCounts = Partial<Record<PlannedWorkStatus, number>>;

export type WorkItemInsight =
  | { kind: "missing_criteria" }
  | { kind: "missing_children"; childKind: "task" | "feature" }
  | { kind: "dependents"; items: InsightItemRef[] }
  | { kind: "pending_dependencies"; items: (InsightItemRef & { status: PlannedWorkStatus })[] }
  | { kind: "children_progress"; children: InsightStatusCounts; grandchildren: InsightStatusCounts }
  | { kind: "possible_duplicates"; items: InsightItemRef[] };

function normalizedTitle(title: string): string {
  // Compara o título inteiro após remover acentos, converter para minúsculas e uniformizar espaços.
  return title.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().trim().replace(/\s+/g, " ");
}

function countByStatus(items: readonly WorkItemInsightBacklogEntry[]): InsightStatusCounts {
  const counts: InsightStatusCounts = {};
  for (const { status } of items) {
    counts[status] = (counts[status] ?? 0) + 1;
  }
  return counts;
}

export function workItemInsights({ draft, backlog, itemId }: WorkItemInsightsInput): WorkItemInsight[] {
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
    if (children.length === 0 && !draft.children.some((child) => child.kind === childKind)) {
      insights.push({ kind: "missing_children", childKind });
    }

    // O andamento usa o status dos itens já salvos no backlog.
    if (children.length > 0) {
      const childIds = new Set(children.map((item) => item.id));
      const grandchildren = otherItems.filter((item) => item.parent_id !== null && childIds.has(item.parent_id));
      insights.push({ kind: "children_progress", children: countByStatus(children), grandchildren: countByStatus(grandchildren) });
    }
  }

  const title = normalizedTitle(draft.title);
  if (title) {
    const duplicates = otherItems.filter((item) => item.kind === draft.kind && normalizedTitle(item.title) === title);
    if (duplicates.length > 0) {
      insights.push({ kind: "possible_duplicates", items: duplicates.map(({ id, title }) => ({ id, title })) });
    }
  }

  return insights;
}
