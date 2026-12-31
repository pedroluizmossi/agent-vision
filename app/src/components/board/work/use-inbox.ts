import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useQueries, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { ApiError, api, type IntegrationInfo, type PlannedWorkItem, type PlannedWorkKind, type Project, type ListedWorkItem } from "@/api";
import { keys, sourceTasksQuery, useRefreshWorkItems, type WorkItemFilters } from "@/lib/daemon";
import { invalidatePlannedWork, type WorkIndex } from "@/lib/planned-work";
import { providerOf, useProviders } from "@/lib/providers";
import { summarizeSourceTasks, useWorkItemsView, type SourceTasksSummary } from "@/lib/work-items";
import { broughtItems, entryKey, inboxEntries, sourceQuery, type InboxEntry } from "./model";

/** A partir daqui a lista do daemon foi cortada. */
const LIST_LIMIT = 50;

interface InboxSource {
  info: IntegrationInfo;
  projectIds: string[];
  filters: WorkItemFilters;
}

export type InboxNotice = { key: string; info: IntegrationInfo } & ({ type: "missing" | "limit" } | { type: "error"; message: string });

/** As fontes dos projetos. A mesma embutida (mesmo repositório ou board) em vários projetos é lida uma vez só. */
function joinSources(projects: Project[], infos: (IntegrationInfo[] | undefined)[], view: { mine: boolean; sprint: boolean }): InboxSource[] {
  const sources = new Map<string, InboxSource>();
  projects.forEach((project, i) => {
    for (const info of infos[i] ?? []) {
      const scope = providerOf(info.provider)?.work_items.source ? info.label : project.id;
      const key = `${info.provider} ${scope}`;
      const seen = sources.get(key);
      if (seen) seen.projectIds.push(project.id);
      else sources.set(key, { info, projectIds: [project.id], filters: { ...(info.mine && { mine: view.mine }), ...(info.sprint && { sprint: view.sprint }) } });
    }
  });
  return [...sources.values()];
}

/** A busca ignora os filtros da Entrada: procura em todos os itens abertos da fonte. */
const searchFilters = (info: IntegrationInfo): WorkItemFilters => ({ ...(info.mine && { mine: false }), ...(info.sprint && { sprint: false }) });

/** A Entrada: os itens abertos das fontes dos projetos que ainda não viraram item planejado. */
export function useInbox(projects: Project[], index: WorkIndex, { q, ready }: { q?: string; ready: boolean }) {
  const { t } = useTranslation();
  const [view] = useWorkItemsView();
  useProviders();
  const integrations = useQueries({
    queries: projects.map((project) => ({
      queryKey: keys.integrations(project.id),
      queryFn: () => api.projectIntegrations(project.id),
      staleTime: 5 * 60_000,
      retry: false,
    })),
  });
  const sources = joinSources(projects, integrations.map((query) => query.data), view);
  const available = sources.filter(({ info }) => info.available);
  const lists = useQueries({
    queries: available.map(({ info, projectIds, filters }) => ({
      queryKey: keys.workItems(projectIds[0]!, info.provider, "", filters),
      queryFn: ({ signal }: { signal: AbortSignal }): Promise<ListedWorkItem[]> =>
        api.workItems(projectIds[0]!, info.provider, "", signal, filters),
      staleTime: 60_000,
      retry: false,
    })),
  });
  // A lista para em 50 e segue os filtros: a busca vai à fonte, em todos os itens abertos dela.
  const term = sourceQuery(q);
  const found = useQueries({
    queries: (term ? available : []).map(({ info, projectIds }) => {
      const filters = searchFilters(info);
      return {
        queryKey: keys.workItems(projectIds[0]!, info.provider, term, filters),
        queryFn: ({ signal }: { signal: AbortSignal }): Promise<ListedWorkItem[]> =>
          api.workItems(projectIds[0]!, info.provider, term, signal, filters),
        staleTime: 60_000,
        retry: false,
      };
    }),
  });
  const columns = useQueries({
    queries: available.map(({ info, projectIds }) => ({
      queryKey: ["work-item-columns", projectIds[0]!, info.provider],
      queryFn: () => api.workItemColumns(projectIds[0]!, info.provider),
      staleTime: 5 * 60_000,
      retry: false,
    })),
  });
  // O que já foi executado de cada item, para não trazer e executar de novo sem saber.
  const ids = available.map((_, i) => [...new Set([...(lists[i]?.data ?? []), ...(found[i]?.data ?? [])].map((item) => item.id))].slice(0, 200));
  const tasks = useQueries({ queries: available.map(({ info, projectIds }, i) => sourceTasksQuery(projectIds[0]!, info, ids[i]!)) });
  const runs = new Map<string, SourceTasksSummary>();
  available.forEach(({ info, projectIds }, i) => {
    const summaries = summarizeSourceTasks(tasks[i]?.data ?? [], info);
    for (const item of [...(lists[i]?.data ?? []), ...(found[i]?.data ?? [])]) {
      const summary = summaries.get(item.id);
      if (summary) runs.set(entryKey(projectIds[0]!, info.provider, item), summary);
    }
  });
  const listed = available.map(({ info, projectIds }, i) => ({ projectIds, provider: info.provider, items: lists[i]?.data ?? [], columns: columns[i]?.data }));
  const searched = term
    ? available.map(({ info, projectIds }, i) => ({ projectIds, provider: info.provider, items: found[i]?.data ?? [], columns: columns[i]?.data, searched: true }))
    : [];
  const entries = inboxEntries([...searched, ...listed], index, q);
  const notices: InboxNotice[] = sources.flatMap((source): InboxNotice[] => {
    const { info, projectIds } = source;
    const base = { key: `${info.provider}:${projectIds[0]}`, info };
    if (!info.available) return [{ ...base, type: "missing" }];
    const list = (term ? found : lists)[available.indexOf(source)];
    // As fontes já estão sendo relidas sem esta (`lib/daemon/cache.ts`).
    if (list?.error instanceof ApiError && list.error.code === "issues_disabled") return [];
    if (list?.isError) return [{ ...base, type: "error", message: list.error.message }];
    return (list?.data?.length ?? 0) >= LIST_LIMIT ? [{ ...base, type: "limit" }] : [];
  });
  const failures = integrations.flatMap((query, i) => query.isError ? [{ project: projects[i]!, message: query.error.message }] : []);

  const refresh = useRefreshWorkItems();
  const [refreshing, setRefreshing] = useState(false);
  return {
    entries,
    /** Execuções por cartão (`InboxEntry.key`). */
    runs,
    runsFailed: tasks.some((query) => query.isError),
    /** A fonte está sendo consultada pela busca em uso. */
    searching: found.some((query) => query.isFetching),
    /** A busca em uso foi à fonte. */
    term,
    /** Achados na fonte que já estão no planejamento. */
    brought: broughtItems(searched, index),
    notices,
    failures,
    loading: !ready || integrations.some((query) => query.isPending) || lists.some((query) => query.isPending),
    /** Nenhum projeto tem fonte de itens. */
    empty: ready && sources.length === 0 && failures.length === 0 && !integrations.some((query) => query.isPending),
    mine: sources.some(({ info }) => info.mine),
    sprint: sources.some(({ info }) => info.sprint),
    refreshing,
    refresh: async () => {
      setRefreshing(true);
      // Buscando, o que está na tela (e o erro, se houve) é da busca: ela também é refeita.
      const results = await Promise.allSettled([
        ...available.map(({ info, projectIds, filters }) =>
          refresh.mutateAsync({ projectId: projectIds[0]!, provider: info.provider, q: "", filters })),
        ...(term ? available : []).map(({ info, projectIds }) =>
          refresh.mutateAsync({ projectId: projectIds[0]!, provider: info.provider, q: term, filters: searchFilters(info) })),
      ]);
      setRefreshing(false);
      const failed = results.find((result) => result.status === "rejected");
      if (failed) toast.error(t("workItems.loadError"), { description: failed.reason instanceof Error ? failed.reason.message : undefined });
    },
  };
}

export type Inbox = ReturnType<typeof useInbox>;

export interface BringOptions {
  parentId?: string;
  /** Execução que passa a responder pelo item. */
  adopt?: string;
  /** Abre o Delegar com o item trazido. */
  delegate?: boolean;
}

/** Traz um item da Entrada para o planejamento de um projeto, já vinculado. */
export function useBring(onDelegate: (item: PlannedWorkItem) => void, onPlan?: (item: PlannedWorkItem) => void) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  const bring = async (entry: InboxEntry, kind: PlannedWorkKind, projectId: string, { parentId, adopt, delegate }: BringOptions = {}) => {
    setBusy((old) => new Set(old).add(entry.key));
    try {
      const item = await api.importPlannedWork(projectId, {
        provider: entry.provider, item: entry.item.id, kind, ...(parentId && { parent_id: parentId }), ...(adopt && { adopt }),
      });
      toast.success(adopt ? t("boardWork.adopted", { title: item.title }) : t(`boardWork.brought.${kind}`, { title: item.title }));
      if (delegate) onDelegate(item);
      if (onPlan && !delegate) onPlan(item);
      else if (kind !== "task") {
        void navigate({ to: ".", search: (s: Record<string, unknown>) => ({ ...s, view: "plan", item: item.id }) } as Parameters<typeof navigate>[0]);
      }
    } catch (e) {
      toast.error(t("boardWork.bringError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      // Também na falha: um 409 diz que o item já foi trazido por outra tela.
      await Promise.all([
        invalidatePlannedWork(client),
        client.invalidateQueries({ queryKey: ["work-items", entry.projectIds[0]] }),
      ]);
      setBusy((old) => {
        const next = new Set(old);
        next.delete(entry.key);
        return next;
      });
    }
  };
  return { busy, bring };
}

export type Bring = ReturnType<typeof useBring>;
