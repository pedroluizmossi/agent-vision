// O Code Mode (experimental) das sessões novas do Claude Code.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";

const KEY = ["code-mode"] as const;

export const useCodeMode = () => useQuery({ queryKey: KEY, queryFn: api.codeMode, retry: false });

export function useSetCodeMode() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (enabled: boolean) => api.setCodeMode(enabled),
    onSuccess: (setting) => client.setQueryData(KEY, setting),
  });
}
