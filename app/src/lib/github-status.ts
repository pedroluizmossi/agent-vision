import { useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type ProjectRepoStatus } from "@/api";
import { keys } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";

export function useGithubStatus() {
  const interval = useUserSettings().repoStatusRefreshMinutes * 60_000;
  const qc = useQueryClient();
  const forceRefresh = useRef(false);
  const query = useQuery({
    queryKey: keys.githubStatus,
    queryFn: () => {
      if (!forceRefresh.current) return api.githubStatus();
      forceRefresh.current = false;
      return api.githubStatus(true);
    },
    retry: false,
    staleTime: interval,
    refetchInterval: interval,
  });

  const refresh = async () => {
    // A atualização manual usa a mesma consulta para compartilhar o carregamento e o resultado.
    await qc.cancelQueries({ queryKey: keys.githubStatus });
    forceRefresh.current = true;
    return query.refetch();
  };

  return { ...query, refresh };
}

export function needsAttention({ git, github }: ProjectRepoStatus): boolean {
  return github.ci === "failure" || github.my_prs_failing > 0 || github.review_requested > 0 || (git?.ahead ?? 0) > 0;
}
