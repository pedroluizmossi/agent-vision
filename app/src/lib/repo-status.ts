import { useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type ProjectRepoStatus } from "@/api";
import { keys } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";

export function useRepoStatus() {
  const interval = useUserSettings().repoStatusRefreshMinutes * 60_000;
  const qc = useQueryClient();
  const forceRefresh = useRef(false);
  const query = useQuery({
    queryKey: keys.repoStatus,
    queryFn: () => {
      if (!forceRefresh.current) return api.repoStatus();
      forceRefresh.current = false;
      return api.repoStatus(true);
    },
    retry: false,
    staleTime: interval,
    refetchInterval: interval,
  });

  const refresh = async () => {
    // A atualização manual usa a mesma consulta para compartilhar o carregamento e o resultado.
    await qc.cancelQueries({ queryKey: keys.repoStatus });
    forceRefresh.current = true;
    return query.refetch();
  };

  return { ...query, refresh };
}

export function needsAttention({ git, remote }: ProjectRepoStatus): boolean {
  return remote.ci === "failure" || remote.my_prs_failing > 0 || remote.review_requested > 0 || (git?.ahead ?? 0) > 0;
}
