// O limite de compactação de cada CLI (ADR 0075).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type AgentKind } from "@/api";

const KEY = ["compaction"] as const;

export const useCompaction = () => useQuery({ queryKey: KEY, queryFn: api.compaction, retry: false });

export function useSetCompaction() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ agent, tokens }: { agent: AgentKind; tokens: number | null }) => api.setCompaction(agent, tokens),
    onSuccess: (settings) => client.setQueryData(KEY, settings),
  });
}
