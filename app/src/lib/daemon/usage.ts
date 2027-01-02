import { useQuery } from "@tanstack/react-query";
import { api, type UsageSource } from "@/api";
import type { Origin } from "@/lib/origin";
import { awaitsComposition } from "@/lib/usage-context";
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
export function useContextTasks(from: string, project: string | undefined, limit: number, enabled: boolean, origin?: Origin) {
  return useQuery({
    queryKey: ["usage-context", "tasks", from, project ?? null, limit, origin],
    queryFn: () => api.contextHistory({ from, project, limit, origin }),
    placeholderData: (previous) => previous,
    enabled,
  });
}

/** O contexto de cada turno de uma tarefa no período. */
export function useContextTurns(task: string, from: string, origin?: Origin) {
  return useQuery({
    queryKey: ["usage-context", "turns", task, from, origin],
    queryFn: () => api.contextHistory({ from, task, origin }),
  });
}

/** De quanto em quanto tempo reler a composição que a CLI ainda não deu. */
const COMPOSITION_RETRY_MS = 4_000;

/**
 * O contexto da conversa inteira, com a composição só do último turno. Busca apenas com `enabled` (a seção ou o popover aberto) e
 * relê quando um turno acaba (`task-sync.ts`), não a cada evento.
 */
export function useConversationContext(task: string, enabled: boolean, informs: boolean) {
  return useQuery({
    queryKey: keys.conversationContext(task),
    queryFn: () => api.contextHistory({ task, parts: "last" }),
    enabled,
    refetchInterval: (query) => (informs && awaitsComposition(query.state.data?.turns.at(-1), Date.now()) ? COMPOSITION_RETRY_MS : false),
  });
}

export function useUsage(days: number, source: UsageSource = "tasks", origin?: Origin) {
  return useQuery({
    queryKey: keys.usage(days, source, origin),
    queryFn: () => api.usage(days, source, origin),
    placeholderData: (previous) => previous,
  });
}


export function useProjectDeliveries(projectId: string) {
  return useQuery({
    queryKey: ["usage", "deliveries", projectId],
    queryFn: () => api.projectDeliveries(projectId),
  });
}
