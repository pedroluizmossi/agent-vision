import { useMemo } from "react";
import { useQuery, type QueryClient } from "@tanstack/react-query";
import { api, type PlannedWorkItem, type PlannedWorkKind, type PlannedWorkLink, type PlannedWorkOverview, type PlannedWorkStatus } from "@/api";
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

/** Põe o item gravado no backlog e no panorama já carregados, e pede a releitura dos dois. */
export function saveWork(client: QueryClient, item: PlannedWorkItem) {
  const put = (items: PlannedWorkItem[]) =>
    items.some(({ id }) => id === item.id) ? items.map((entry) => (entry.id === item.id ? item : entry)) : [...items, item];
  client.setQueryData<PlannedWorkItem[]>(plannedWorkKey(item.project_id), (old) => old && put(old));
  client.setQueryData<PlannedWorkOverview>(plannedWorkOverviewKey, (old) => old && { ...old, items: put(old.items) });
  return invalidatePlannedWork(client);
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

export const linkKey = (projectId: string, provider: string, item: string) => `${projectId} ${provider} ${item}`;

export interface WorkIndex {
  items: PlannedWorkItem[];
  byId: Map<string, PlannedWorkItem>;
  /** Execução → item atribuído. Auxiliares não aparecem: valem pela execução raiz. */
  byExecution: Map<string, string>;
  /** Item → todas as execuções atribuídas a ele, da mais antiga à mais nova. */
  executionsOf: Map<string, string[]>;
  /** Item → vínculo com o backlog externo. */
  links: Map<string, PlannedWorkLink>;
  /** Endereços já vinculados, em qualquer projeto: a Entrada não os mostra. */
  linkedUrls: Set<string>;
  /** O mesmo por `linkKey`, para os itens sem endereço. */
  linkedIds: Set<string>;
}

const EMPTY_INDEX: WorkIndex = { items: [], byId: new Map(), byExecution: new Map(), executionsOf: new Map(), links: new Map(), linkedUrls: new Set(), linkedIds: new Set() };

export function indexWork(overview: PlannedWorkOverview | undefined): WorkIndex {
  if (!overview) return EMPTY_INDEX;
  const executionsOf = new Map<string, string[]>();
  for (const { item_id, execution_id } of overview.executions) {
    const list = executionsOf.get(item_id);
    if (list) list.push(execution_id);
    else executionsOf.set(item_id, [execution_id]);
  }
  return {
    items: overview.items,
    byId: new Map(overview.items.map((item) => [item.id, item])),
    byExecution: new Map(overview.executions.map((link) => [link.execution_id, link.item_id])),
    executionsOf,
    links: new Map(overview.links.map((link) => [link.item_id, link])),
    linkedUrls: new Set(overview.links.flatMap((link) => (link.url ? [link.url] : []))),
    // Fonte sem página (plugin): o item se reconhece pelo id, dentro do projeto.
    linkedIds: new Set(overview.links.flatMap((link) => {
      const item = overview.items.find(({ id }) => id === link.item_id);
      return item ? [linkKey(item.project_id, link.provider, link.item)] : [];
    })),
  };
}

/** A consulta do panorama, para quem mostra carregamento e erro. */
export function useWorkOverview(enabled = true) {
  return useQuery({
    queryKey: plannedWorkOverviewKey,
    queryFn: ({ signal }) => api.plannedWorkOverview(signal),
    enabled,
    refetchInterval: 10_000,
  });
}

/**
 * O planejamento de todos os projetos (quadro, lateral, execução, mural, paleta, início e uso). Uma
 * consulta só, compartilhada; `enabled` desliga quando nenhuma
 * configuração pede o planejamento ali.
 */
export function useWorkIndex(enabled = true): WorkIndex {
  const query = useWorkOverview(enabled);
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
 * A árvore de um projeto (ou de todos, sem `projectId`) na ordem de criação. Sem `accepted`, some o
 * item aceito que não tem descendente em aberto; um pai aceito com filho em aberto fica, para o filho
 * não perder o lugar. `keep` mantém um item mesmo aceito (o que está aberto no detalhe). Com `q`, ficam
 * os itens achados e os ancestrais deles.
 */
export function workTree(
  items: PlannedWorkItem[],
  projectId: string | undefined,
  { accepted, q, keep }: { accepted: boolean; q?: string; keep?: string },
): WorkTreeNode[] {
  const own = projectId ? items.filter((item) => item.project_id === projectId) : items;
  const found = q?.trim() ? new Set(matchWork(own, q, Number.POSITIVE_INFINITY).map(({ id }) => id)) : null;
  const nodes = new Map(own.map((item): [string, WorkTreeNode] => [item.id, { item, children: [] }]));
  const roots: WorkTreeNode[] = [];
  for (const node of nodes.values()) {
    const parent = node.item.parent_id && node.item.parent_id !== node.item.id ? nodes.get(node.item.parent_id) : undefined;
    (parent ? parent.children : roots).push(node);
  }
  if (accepted && !found) return roots;
  const prune = (list: WorkTreeNode[]): WorkTreeNode[] =>
    list.flatMap((node) => {
      const children = prune(node.children);
      const { id, status } = node.item;
      const shown = (accepted || status !== "accepted" || id === keep) && (!found || found.has(id));
      return shown || children.length > 0 ? [{ ...node, children }] : [];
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

/** Tarefas abaixo do item, na ordem do backlog. */
export function descendantTasks(item: PlannedWorkItem, items: PlannedWorkItem[]): PlannedWorkItem[] {
  const parents = new Map(items.map((work) => [work.id, work.parent_id]));
  const under = (id: string) => {
    for (let parent = parents.get(id) ?? null, depth = 0; parent && depth < 3; parent = parents.get(parent) ?? null, depth++) {
      if (parent === item.id) return true;
    }
    return false;
  };
  return items.filter((work) => work.kind === "task" && under(work.id));
}

/** Progresso da linha: as tarefas abaixo do item ou, sem nenhuma, os filhos diretos. */
export function workProgress(items: PlannedWorkItem[], item: PlannedWorkItem): { accepted: number; total: number } {
  const tasks = descendantTasks(item, items);
  if (tasks.length === 0) return childProgress(items, item.id);
  return { accepted: tasks.filter((work) => work.status === "accepted").length, total: tasks.length };
}

/** Dependências ainda sem aceite (ou apagadas, que contam como pendentes). */
export function pendingDependencies(item: PlannedWorkItem, byId: Map<string, PlannedWorkItem>): { id: string; work?: PlannedWorkItem }[] {
  return item.dependencies.map((id) => ({ id, work: byId.get(id) })).filter(({ work }) => work?.status !== "accepted");
}

export function childrenAccepted(item: PlannedWorkItem, items: PlannedWorkItem[]): boolean {
  const { accepted, total } = childProgress(items, item.id);
  return accepted === total;
}

/** Falta confirmar a integração exigida. O merge feito pelo daemon já a cumpre (`integrated`). */
export const awaitsIntegration = (item: PlannedWorkItem): boolean => item.integration_required && !item.integrated;

/** O item aceita uma execução agora? Quem decide é o daemon (`blocked`). */
export const canExecute = (item: PlannedWorkItem): boolean => !item.blocked;

/** O pedido que o Delegar recebe para executar o item, com o prompt que o daemon montou. */
export async function delegateRequest(item: PlannedWorkItem, lang: "en" | "pt", coordinator?: string): Promise<DelegatePlannedWork> {
  const coordinates = item.kind !== "task";
  const { prompt } = await api.plannedWorkPrompt(item.project_id, item.id, lang);
  return {
    kind: "planned-work",
    projectId: item.project_id,
    id: item.id,
    title: item.title,
    prompt,
    ...(coordinates && coordinator && { preset: coordinator }),
    coordinates,
    integrates: item.integration_required,
  };
}

/** Quantos filhos diretos do item já foram aceitos, para o progresso de features e épicos. */
export function childProgress(items: PlannedWorkItem[], id: string): { accepted: number; total: number } {
  const children = items.filter((item) => item.parent_id === id);
  return { accepted: children.filter((item) => item.status === "accepted").length, total: children.length };
}
