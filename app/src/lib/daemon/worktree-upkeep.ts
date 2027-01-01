// O que o daemon encerra e limpa sozinho nas worktrees (ADR 0121). As opções ficam nele.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";

const MERGED = ["close-when-merged"] as const;
const BUILDS = ["build-cleanup"] as const;

export const useCloseWhenMerged = () => useQuery({ queryKey: MERGED, queryFn: api.closeWhenMerged, retry: false });

export function useSetCloseWhenMerged() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (enabled: boolean) => api.setCloseWhenMerged(enabled),
    onSuccess: (setting) => client.setQueryData(MERGED, setting),
  });
}

export const useBuildCleanup = () => useQuery({ queryKey: BUILDS, queryFn: api.buildCleanup, retry: false });

export function useSetBuildCleanup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (days: number | null) => api.setBuildCleanup(days),
    onSuccess: (setting) => client.setQueryData(BUILDS, setting),
  });
}

/** Conta (`dryRun`) ou apaga. Apagar muda o tamanho das worktrees abertas. */
export function useCleanBuilds() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ days, dryRun }: { days: number; dryRun: boolean }) => ({ ...await api.cleanBuilds(days, dryRun), days }),
    onSuccess: (report) => (report.dry_run ? undefined : client.invalidateQueries({ queryKey: ["worktrees"] })),
  });
}
