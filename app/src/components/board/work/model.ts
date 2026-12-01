// Regras puras da visão Trabalho: em que coluna e faixa cada item fica e o que um arrasto pede ao daemon.
import type { IntegrationProvider, PlannedWorkItem, PlannedWorkStatus, Project, ListedWorkItem } from "@/api";
import { itemNumber } from "@/lib/work-item-sources";
import { canExecute, linkKey, type WorkIndex } from "@/lib/planned-work";

export const WORK_VIEW_COLUMNS = ["open", "in_progress", "attention", "accepted"] as const;
export type WorkColumn = (typeof WORK_VIEW_COLUMNS)[number];
export const INBOX = "inbox";

const COLUMN: Record<PlannedWorkStatus, WorkColumn> = {
  open: "open",
  in_progress: "in_progress",
  waiting: "attention",
  in_review: "attention",
  accepted: "accepted",
};
export const columnOf = (item: PlannedWorkItem): WorkColumn => COLUMN[item.status];

export const WORK_GROUPINGS = ["none", "feature", "project"] as const;
export type WorkGrouping = (typeof WORK_GROUPINGS)[number];
/** Dias de aceite mostrados na coluna Aceito. */
export const WORK_PERIODS = ["7", "30", "all"] as const;
export type WorkPeriod = (typeof WORK_PERIODS)[number];

const fold = (text: string) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();

/** Todas as palavras da busca em algum dos textos, sem diferenciar acentos. */
export function matches(texts: readonly (string | null | undefined)[], q: string | undefined): boolean {
  const words = fold(q ?? "").split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const text = fold(texts.filter(Boolean).join(" "));
  return words.every((word) => text.includes(word));
}

export function featureOf(index: WorkIndex, item: PlannedWorkItem): PlannedWorkItem | undefined {
  if (item.kind === "feature") return item;
  const parent = item.kind === "task" && item.parent_id ? index.byId.get(item.parent_id) : undefined;
  return parent?.kind === "feature" ? parent : undefined;
}

/** Os cartões da visão: as tarefas, e a feature ou o épico só quando espera o usuário. */
export function workCards(
  index: WorkIndex,
  { projectId, q, period, now }: { projectId?: string; q?: string; period: WorkPeriod; now: number },
): PlannedWorkItem[] {
  const since = period === "all" ? null : now - Number(period) * 86_400_000;
  return index.items.filter((item) => {
    if (projectId && item.project_id !== projectId) return false;
    if (item.kind !== "task" && columnOf(item) !== "attention") return false;
    if (item.status === "accepted" && since !== null && !(item.accepted_at && Date.parse(item.accepted_at) >= since)) return false;
    const link = index.links.get(item.id);
    const feature = item.kind === "task" ? featureOf(index, item) : undefined;
    return matches([item.title, item.description, feature?.title, link && itemNumber(link.provider, link.item)], q);
  });
}

/** Dependências ainda não aceitas; uma que não existe mais aparece pelo id. */
export function pendingDependencies(index: WorkIndex, item: PlannedWorkItem): string[] {
  return item.dependencies.flatMap((id) => {
    const work = index.byId.get(id);
    return work?.status === "accepted" ? [] : [work?.title ?? id];
  });
}

export interface WorkLane {
  key: string;
  feature?: PlannedWorkItem;
  project?: Project;
  items: PlannedWorkItem[];
  accepted: number;
  total: number;
}

/** As faixas da visão, na ordem dos itens; as de tarefas sem feature ficam no fim. */
export function workLanes(
  index: WorkIndex,
  cards: PlannedWorkItem[],
  grouping: WorkGrouping,
  { projects, projectId, q }: { projects: Project[]; projectId?: string; q?: string },
): WorkLane[] {
  const lane = (key: string, all: PlannedWorkItem[], rest: Partial<WorkLane> = {}): WorkLane => {
    const tasks = all.filter((item) => item.kind === "task");
    return { key, items: [], accepted: tasks.filter((item) => item.status === "accepted").length, total: tasks.length, ...rest };
  };
  if (grouping === "none") return [{ ...lane("", index.items), items: cards }];
  if (grouping === "project") {
    return projects
      .filter((project) => !projectId || project.id === projectId)
      .map((project) => lane(project.id, index.items.filter((item) => item.project_id === project.id), {
        project,
        items: cards.filter((item) => item.project_id === project.id),
      }))
      .filter(({ items }) => items.length > 0);
  }
  const byFeature = new Map<string, PlannedWorkItem[]>();
  for (const item of cards) {
    const key = featureOf(index, item)?.id ?? "";
    const list = byFeature.get(key);
    if (list) list.push(item);
    else byFeature.set(key, [item]);
  }
  const lanes = index.items
    .filter((item) => item.kind === "feature" && (!projectId || item.project_id === projectId))
    // Feature em aberto tem faixa mesmo sem cartão, para receber da Entrada; na busca, só com cartão.
    .filter((feature) => byFeature.has(feature.id) || (!q && feature.status !== "accepted"))
    .map((feature) => lane(feature.id, index.items.filter((item) => item.parent_id === feature.id), {
      feature,
      items: byFeature.get(feature.id) ?? [],
    }));
  const loose = byFeature.get("");
  if (loose) {
    lanes.push(lane("none", index.items.filter((item) => item.kind === "task" && !featureOf(index, item) && (!projectId || item.project_id === projectId)), { items: loose }));
  }
  return lanes;
}

/** A lista de um estado numa faixa, como o `Board` a conhece. */
export const listId = (lane: string, column: WorkColumn) => `${column}@${lane}`;
export function parseList(list: string): { column: string; lane: string } {
  const at = list.indexOf("@");
  return at === -1 ? { column: list, lane: "" } : { column: list.slice(0, at), lane: list.slice(at + 1) };
}

/** Um item de fora, ainda não trazido. */
export interface InboxEntry {
  key: string;
  item: ListedWorkItem;
  provider: IntegrationProvider;
  /** Projetos em que o item pode entrar; o primeiro é o de onde a lista veio. */
  projectIds: string[];
}

export interface InboxSourceList {
  projectIds: string[];
  provider: IntegrationProvider;
  items: readonly ListedWorkItem[];
  /** A lista já veio filtrada pela fonte: a busca local não a corta de novo. */
  searched?: boolean;
}

/** Junta as listas das fontes: sem os já vinculados e com a mesma url uma vez só, guardando os projetos. */
export function inboxEntries(lists: readonly InboxSourceList[], linked: Pick<WorkIndex, "linkedUrls" | "linkedIds">, q?: string): InboxEntry[] {
  const entries = new Map<string, InboxEntry>();
  for (const { projectIds, provider, items, searched } of lists) {
    for (const item of items) {
      if (item.url ? linked.linkedUrls.has(item.url) : projectIds.some((id) => linked.linkedIds.has(linkKey(id, provider, item.id)))) continue;
      if (!searched && !matches([item.title, itemNumber(provider, item.id, item.kind), ...item.labels], q)) continue;
      const key = `${INBOX}:${item.url || `${projectIds[0]}:${provider}:${item.id}`}`;
      const seen = entries.get(key);
      if (seen) seen.projectIds = [...new Set([...seen.projectIds, ...projectIds])];
      else entries.set(key, { key, item, provider, projectIds: [...projectIds] });
    }
  }
  return [...entries.values()];
}

/** A busca que vale a pena mandar à fonte: um número, ou ao menos duas letras. */
export function sourceQuery(text: string | undefined): string {
  const q = (text ?? "").trim();
  return /^#?\d+$/.test(q) || q.length >= 2 ? q : "";
}

/** Dos achados na fonte, os que já estão no planejamento: a busca leva ao item em vez de não mostrar nada. */
export function broughtItems(lists: readonly InboxSourceList[], index: WorkIndex): PlannedWorkItem[] {
  const byUrl = new Map<string, string>();
  const byKey = new Map<string, string>();
  for (const link of index.links.values()) {
    const item = index.byId.get(link.item_id);
    if (!item) continue;
    if (link.url) byUrl.set(link.url, item.id);
    else byKey.set(linkKey(item.project_id, link.provider, link.item), item.id);
  }
  const ids = new Set<string>();
  for (const { projectIds, provider, items } of lists) {
    for (const item of items) {
      const id = item.url ? byUrl.get(item.url) : projectIds.map((p) => byKey.get(linkKey(p, provider, item.id))).find(Boolean);
      if (id) ids.add(id);
    }
  }
  return [...ids].flatMap((id) => index.byId.get(id) ?? []);
}

/** Os projetos em que um item da Entrada pode cair numa faixa. */
export function landing(entry: InboxEntry, lane: WorkLane | undefined): string[] {
  if (lane?.feature) {
    return lane.feature.status !== "accepted" && entry.projectIds.includes(lane.feature.project_id) ? [lane.feature.project_id] : [];
  }
  if (lane?.project) return entry.projectIds.filter((id) => id === lane.project!.id);
  return entry.projectIds;
}

export type WorkDrop = "import" | "delegate" | "accept" | "detail";

/** O que soltar o cartão pede; `null` quando o destino não o recebe. */
export function dropAction(
  moved: { item?: PlannedWorkItem; entry?: InboxEntry; lane?: WorkLane },
  from: string,
  to: string,
): WorkDrop | null {
  const source = parseList(from);
  const target = parseList(to);
  if (moved.entry) return target.column === "open" && landing(moved.entry, moved.lane).length > 0 ? "import" : null;
  const { item } = moved;
  if (!item || source.lane !== target.lane) return null;
  if (item.kind === "task" && item.status === "open" && target.column === "in_progress") {
    return canExecute(item) ? "delegate" : null;
  }
  if (item.status === "in_review" && target.column === "accepted") return item.integration_required ? "detail" : "accept";
  return null;
}
