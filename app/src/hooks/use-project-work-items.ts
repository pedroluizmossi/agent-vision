import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type IntegrationProvider } from "@/api";
import { useProjectIntegrations, useSourceTasks, useWorkItems, type WorkItemFilters } from "@/lib/daemon";
import { useProviders } from "@/lib/providers";
import { summarizeSourceTasks, type WorkItemsView } from "@/lib/work-items";

/** Fonte, itens abertos, a ordem das colunas na fonte (vazia sem ela) e as tarefas de cada item, para o projeto e os filtros dados. */
export function useProjectWorkItems(projectId: string | null, view: WorkItemsView, q = "") {
  useProviders();
  const sources = useProjectIntegrations(projectId ?? undefined);
  const source = sources.data?.find((s) => s.provider === view.provider) ?? sources.data?.[0];
  // Sem fonte, as consultas ficam desligadas (`ready`/`ids` vazios); o id vazio só preenche a chave.
  const provider: IntegrationProvider = source?.provider ?? "";
  const filters: WorkItemFilters = { ...(source?.mine && { mine: view.mine }), ...(source?.sprint && { sprint: view.sprint }) };
  const ready = !!projectId && source?.available === true;
  const items = useWorkItems(projectId ?? "", provider, q, ready, filters);
  const list = useMemo(() => items.data ?? [], [items.data]);
  const ids = useMemo(() => list.map((item) => item.id), [list]);
  const tasks = useSourceTasks(projectId ?? "", source, ids);
  const summaries = useMemo(() => summarizeSourceTasks(tasks.data ?? [], source), [tasks.data, source]);
  const columns = useQuery({
    queryKey: ["work-item-columns", projectId, provider],
    queryFn: () => api.workItemColumns(projectId!, provider),
    enabled: ready,
    staleTime: 5 * 60_000,
    retry: false,
  });
  return { sources, source, provider, filters, ready, items, list, summaries, tasksFailed: tasks.isError, columns: columns.data };
}
