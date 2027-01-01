// O Coveiro: a triagem das worktrees em revisão, o descarte com cópia e os laudos (ADR 0124).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type ModelLevel, type WorktreeTriage } from "@/api";

const KEY = ["worktree-triage"] as const;

/** Lê cada worktree inteira: só com a tela aberta, e de novo só quando alguém pede. */
export const useWorktreeTriage = (enabled: boolean) =>
  useQuery({ queryKey: KEY, queryFn: api.worktreeTriage, enabled, staleTime: 0, refetchOnWindowFocus: false, retry: false });

export function useRefreshTriage() {
  const client = useQueryClient();
  return () => client.invalidateQueries({ queryKey: KEY });
}

/** O tamanho das worktrees, se outra tela já o mediu: medir aqui atrasaria a triagem. */
export const useKnownSizes = () => useQuery({ queryKey: ["worktrees"], queryFn: api.worktrees, enabled: false }).data;

export function useBuryWorktrees() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (items: readonly WorktreeTriage[]) => api.buryWorktrees(items.map(({ task, stamp }) => ({ id: task.id, stamp }))),
    // As tarefas em si chegam pelo WebSocket.
    onSettled: () => {
      void client.invalidateQueries({ queryKey: KEY });
      void client.invalidateQueries({ queryKey: ["worktrees"] });
    },
  });
}

export function useAskOpinions() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ ids, level }: { ids: string[]; level: ModelLevel }) => api.askOpinions(ids, level),
    onSuccess: () => client.invalidateQueries({ queryKey: KEY }),
  });
}
