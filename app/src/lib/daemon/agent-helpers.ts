// As ajudas ao agent que ficam no daemon (`crates/core/src/manager/agent_helpers.rs`).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type AgentHelpers } from "@/api";

const KEY = ["agent-helpers"] as const;

export const useAgentHelpers = () => useQuery({ queryKey: KEY, queryFn: api.agentHelpers, retry: false });

export function useSaveAgentHelpers() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (change: Partial<AgentHelpers>) => api.saveAgentHelpers(change),
    onSuccess: (helpers) => client.setQueryData(KEY, helpers),
  });
}
