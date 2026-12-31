// O que não está bem no agent-vision agora. Quem diz é o daemon; a aba Sistema, o painel do assistente e o aviso do cabeçalho leem
// o mesmo cache.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";
import { useHealth, useSystem } from "@/lib/daemon";
import { keys } from "@/lib/daemon/cache";
import { isSystemProblem } from "@/lib/problems";
import { connectionState } from "@/lib/system-diagnostics";

/** Enquanto a tela está aberta, o que muda sem aviso no barramento (avisos perdidos, uso dos plugins). */
const REFRESH_MS = 15_000;

/** A lista de agora, sem abrir processo: vale a última conferência que alguma tela fez. */
export function useProblems(live = false) {
  return useQuery({ queryKey: keys.problems, queryFn: () => api.problems(), retry: false, refetchInterval: live ? REFRESH_MS : false });
}

export function useSystemProblems(active: boolean) {
  const qc = useQueryClient();
  const system = useSystem(active);
  const health = useHealth(active);
  const check = useQuery({
    queryKey: keys.problemsCheck,
    queryFn: async () => {
      const report = await api.problems(true);
      qc.setQueryData(keys.problems, report);
      return report.checked_at;
    },
    enabled: active, retry: false, staleTime: 5 * 60_000,
  });
  const report = useProblems(active).data;
  const connection = connectionState(
    { data: system.data, error: system.error ?? undefined, updatedAt: system.dataUpdatedAt },
    { data: health.data, error: health.error ?? undefined, updatedAt: health.dataUpdatedAt },
  );
  return {
    system: system.data, health: health.data, connection,
    problems: (report?.problems ?? []).filter(isSystemProblem),
    /** Ainda falta uma resposta: dizer "tudo certo" agora seria cedo. */
    checking: system.isPending || health.isPending || check.isPending,
    /** Não deu para conferir: a lista vazia não quer dizer que está tudo certo. */
    unchecked: check.isError,
  };
}
