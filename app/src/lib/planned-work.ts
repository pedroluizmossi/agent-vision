import { useMemo } from "react";
import { useQuery, type QueryClient } from "@tanstack/react-query";
import { api, type PlannedWorkItem, type PlannedWorkKind, type PlannedWorkOverview, type PlannedWorkStatus } from "@/api";
import type { WorkTrail } from "@/lib/user-settings";

export const WORK_KINDS = ["epic", "feature", "task"] as const;

export const PARENT_KIND: Record<PlannedWorkKind, PlannedWorkKind | null> = {
  epic: null,
  feature: "epic",
  task: "feature",
};

/** Tudo do planejamento começa por esta chave: invalidar ela atualiza o backlog e o panorama. */
const ROOT_KEY = "planned-work";
export const plannedWorkKey = (projectId: string) => [ROOT_KEY, projectId] as const;
export const plannedWorkOverviewKey = [ROOT_KEY] as const;

/** Depois de gravar um item: o backlog do projeto e o panorama usado pelas outras telas. */
export function invalidatePlannedWork(client: QueryClient) {
  return client.invalidateQueries({ queryKey: plannedWorkOverviewKey });
}

export function usePlannedWork(projectId: string, enabled: boolean) {
  return useQuery({
    queryKey: plannedWorkKey(projectId),
    queryFn: ({ signal }) => api.plannedWork(projectId, signal),
    enabled,
    refetchOnMount: "always",
    refetchInterval: 5_000,
  });
}

export interface WorkIndex {
  items: PlannedWorkItem[];
  byId: Map<string, PlannedWorkItem>;
  /** Execução → item atribuído. Auxiliares não aparecem: valem pela execução raiz. */
  byExecution: Map<string, string>;
}

const EMPTY_INDEX: WorkIndex = { items: [], byId: new Map(), byExecution: new Map() };

export function indexWork(overview: PlannedWorkOverview | undefined): WorkIndex {
  if (!overview) return EMPTY_INDEX;
  return {
    items: overview.items,
    byId: new Map(overview.items.map((item) => [item.id, item])),
    byExecution: new Map(overview.executions.map((link) => [link.execution_id, link.item_id])),
  };
}

/**
 * O planejamento de todos os projetos, para as telas fora do backlog (lateral, execução, quadro,
 * mural, paleta, início e uso). Uma consulta só, compartilhada; `enabled` desliga quando nenhuma
 * configuração pede o planejamento ali.
 */
export function useWorkIndex(enabled = true): WorkIndex {
  const query = useQuery({
    queryKey: plannedWorkOverviewKey,
    queryFn: ({ signal }) => api.plannedWorkOverview(signal),
    enabled,
    refetchInterval: 10_000,
  });
  return useMemo(() => indexWork(enabled ? query.data : undefined), [enabled, query.data]);
}

/** O item planejado de uma execução: o dela ou, para um auxiliar, o da execução raiz. */
export function workOf(index: WorkIndex, task: { id: string; root_id?: string | null }): PlannedWorkItem | undefined {
  const id = index.byExecution.get(task.id) ?? (task.root_id ? index.byExecution.get(task.root_id) : undefined);
  return id ? index.byId.get(id) : undefined;
}

/** Do épico até o item, seguindo `parent_id`. Para num ciclo ou num pai que não existe mais. */
export function workPath(index: WorkIndex, item: PlannedWorkItem): PlannedWorkItem[] {
  const path = [item];
  const seen = new Set([item.id]);
  for (let id = item.parent_id; id && !seen.has(id); ) {
    const parent = index.byId.get(id);
    if (!parent) break;
    path.unshift(parent);
    seen.add(id);
    id = parent.parent_id;
  }
  return path;
}

/** O pedaço do caminho que a configuração pede: tudo, só o item e o pai dele, ou nada. */
export function trimTrail(path: PlannedWorkItem[], mode: WorkTrail): PlannedWorkItem[] {
  if (mode === "off") return [];
  return mode === "parent" ? path.slice(-2) : path;
}

/** O rótulo curto de um cartão: a feature da tarefa planejada, ou o próprio item sem feature. */
export function cardWork(index: WorkIndex, item: PlannedWorkItem): PlannedWorkItem {
  const parent = item.kind === "task" && item.parent_id ? index.byId.get(item.parent_id) : undefined;
  return parent ?? item;
}

export interface WorkTreeNode {
  item: PlannedWorkItem;
  children: WorkTreeNode[];
}

/**
 * A árvore de um projeto na ordem de criação. Sem `accepted`, some o item aceito que não tem
 * descendente em aberto; um pai aceito com filho em aberto fica, para o filho não perder o lugar.
 */
export function workTree(items: PlannedWorkItem[], projectId: string, { accepted }: { accepted: boolean }): WorkTreeNode[] {
  const own = items.filter((item) => item.project_id === projectId);
  const nodes = new Map(own.map((item): [string, WorkTreeNode] => [item.id, { item, children: [] }]));
  const roots: WorkTreeNode[] = [];
  for (const node of nodes.values()) {
    const parent = node.item.parent_id && node.item.parent_id !== node.item.id ? nodes.get(node.item.parent_id) : undefined;
    (parent ? parent.children : roots).push(node);
  }
  if (accepted) return roots;
  const prune = (list: WorkTreeNode[]): WorkTreeNode[] =>
    list.flatMap((node) => {
      const children = prune(node.children);
      return node.item.status === "accepted" && children.length === 0 ? [] : [{ ...node, children }];
    });
  return prune(roots);
}

/** Estados que esperam alguém: revisão do usuário ou decisão pedida pelo agent. */
export const ATTENTION_STATUSES: readonly PlannedWorkStatus[] = ["in_review", "waiting"];

export function needsAttention(items: PlannedWorkItem[]): PlannedWorkItem[] {
  return items.filter((item) => ATTENTION_STATUSES.includes(item.status));
}

/** Busca da paleta: título ou descrição contendo todas as palavras, sem diferenciar acentos. */
export function matchWork(items: PlannedWorkItem[], query: string, limit = 8): PlannedWorkItem[] {
  const fold = (text: string) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return items
    .filter((item) => {
      const text = fold(`${item.title} ${item.description}`);
      return words.every((word) => text.includes(word));
    })
    .slice(0, limit);
}

export interface DelegatePlannedWork {
  kind: "planned-work";
  projectId: string;
  id: string;
  title: string;
  prompt: string;
  /** Id do preset que o Delegar escolhe (o coordenador de uma feature); ignorado se não existir. */
  preset?: string;
  /** Feature ou épico: quem executa é um coordenador. */
  coordinates?: boolean;
  /** O item exige integração: a execução precisa de worktree. */
  integrates?: boolean;
}

export function isDelegatePlannedWork(value: unknown): value is DelegatePlannedWork {
  return typeof value === "object" && value !== null &&
    "kind" in value && value.kind === "planned-work" &&
    "projectId" in value && typeof value.projectId === "string" &&
    "id" in value && typeof value.id === "string" &&
    "title" in value && typeof value.title === "string" &&
    "prompt" in value && typeof value.prompt === "string" &&
    (!("preset" in value) || value.preset === undefined || typeof value.preset === "string");
}

/** As colunas do quadro do planejamento, na ordem do ciclo do item (ADR 0016). */
export const WORK_COLUMNS: readonly PlannedWorkStatus[] = ["open", "in_progress", "waiting", "in_review", "accepted"];

/**
 * Os itens de um nível (tarefas, features ou épicos) separados por estado, filtrados pelo projeto
 * e pelas palavras da busca. A ordem dentro da coluna é a de criação.
 */
export function plannedColumns(
  items: PlannedWorkItem[],
  { kind, projectId, q }: { kind: PlannedWorkKind; projectId?: string; q?: string },
): Record<PlannedWorkStatus, PlannedWorkItem[]> {
  const columns = Object.fromEntries(WORK_COLUMNS.map((status) => [status, [] as PlannedWorkItem[]])) as Record<PlannedWorkStatus, PlannedWorkItem[]>;
  const level = items.filter((item) => item.kind === kind && (!projectId || item.project_id === projectId));
  const shown = q?.trim() ? matchWork(level, q, Number.POSITIVE_INFINITY) : level;
  for (const item of shown) columns[item.status].push(item);
  return columns;
}

/** Quantos filhos diretos do item já foram aceitos, para o progresso de features e épicos. */
export function childProgress(items: PlannedWorkItem[], id: string): { accepted: number; total: number } {
  const children = items.filter((item) => item.parent_id === id);
  return { accepted: children.filter((item) => item.status === "accepted").length, total: children.length };
}
