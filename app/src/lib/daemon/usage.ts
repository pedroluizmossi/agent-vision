import { useQuery } from "@tanstack/react-query";
import { api, type UsageSource } from "@/api";
import { keys } from "./cache";

export function useToolUsage(days: number, source: UsageSource = "tasks") {
  return useQuery({
    queryKey: ["tool-usage", days, source],
    queryFn: () => (source === "tasks" ? api.toolUsage(days) : api.toolUsage(days, source)),
    placeholderData: (previous) => previous,
  });
}

export function useHourActivity(days: number, source: UsageSource = "tasks") {
  return useQuery({ queryKey: ["hour-activity", days, source], queryFn: () => api.hourActivity(days, source), placeholderData: (previous) => previous });
}

export function useCostliestTasks(days: number, limit: number, enabled = true) {
  return useQuery({
    queryKey: ["costliest-tasks", days, limit],
    queryFn: () => api.costliestTasks(days, limit),
    placeholderData: (previous) => previous,
    enabled,
  });
}

/** As tarefas cujo contexto mais cresce. `from`: o começo do período; `project`: o recorte da barra de projetos. */
export function useContextTasks(from: string, project: string | undefined, limit: number, enabled: boolean) {
  return useQuery({
    queryKey: ["usage-context", "tasks", from, project ?? null, limit],
    queryFn: () => api.contextHistory({ from, project, limit }),
    placeholderData: (previous) => previous,
    enabled,
  });
}

/** O contexto de cada turno de uma tarefa no período. */
export function useContextTurns(task: string, from: string) {
  return useQuery({
    queryKey: ["usage-context", "turns", task, from],
    queryFn: () => api.contextHistory({ from, task }),
  });
}

export function useUsage(days: number, source: UsageSource = "tasks") {
  return useQuery({
    queryKey: keys.usage(days, source),
    queryFn: () => (source === "tasks" ? api.usage(days) : api.usage(days, source)),
    placeholderData: (previous) => previous,
  });
}


export function useProjectDeliveries(projectId: string) {
  return useQuery({
    queryKey: ["usage", "deliveries", projectId],
    queryFn: () => api.projectDeliveries(projectId),
  });
}
