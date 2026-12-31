// Se as worktrees novas recebem os arquivos do `.worktreeinclude` do projeto.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";

const KEY = ["worktree-include"] as const;

export const useWorktreeInclude = () => useQuery({ queryKey: KEY, queryFn: api.worktreeInclude, retry: false });

export function useSetWorktreeInclude() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (enabled: boolean) => api.setWorktreeInclude(enabled),
    onSuccess: (setting) => client.setQueryData(KEY, setting),
  });
}
