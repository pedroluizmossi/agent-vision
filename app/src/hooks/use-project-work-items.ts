import { useMemo } from "react";
import type { IntegrationProvider } from "@/api";
import { useProjectIntegrations, useSourceTasks, useWorkItems, type WorkItemFilters } from "@/lib/daemon";
import { summarizeSourceTasks, type WorkItemsView } from "@/lib/work-items";

/** Fonte, itens abertos e as tarefas de cada item, para o projeto e os filtros dados. */
export function useProjectWorkItems(projectId: string | null, view: WorkItemsView, q = "") {
  const sources = useProjectIntegrations(projectId ?? undefined);
  const source = sources.data?.find((s) => s.provider === view.provider) ?? sources.data?.[0];
  // Sem fonte, as consultas ficam desligadas (`ready`/`ids` vazios); o id vazio só preenche a chave.
  const provider: IntegrationProvider = source?.provider ?? "";
  const filters: WorkItemFilters = { mine: view.mine, ...(source?.sprint && { sprint: view.sprint }) };
  const ready = !!projectId && source?.available === true;
  const items = useWorkItems(projectId ?? "", provider, q, ready, filters);
  const list = useMemo(() => items.data ?? [], [items.data]);
  const ids = useMemo(() => list.map((item) => item.id), [list]);
  const tasks = useSourceTasks(projectId ?? "", provider, ids);
  const summaries = useMemo(() => summarizeSourceTasks(tasks.data ?? []), [tasks.data]);
  return { sources, source, provider, filters, ready, items, list, summaries };
}
