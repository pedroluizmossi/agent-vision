// Encurtar o detalhe das ferramentas nas tarefas antigas (ADR 0120). A opção fica no daemon.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";

const KEY = ["history-retention"] as const;

export const useHistoryRetention = () => useQuery({ queryKey: KEY, queryFn: api.historyRetention, retry: false });

export function useSetHistoryRetention() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (days: number | null) => api.setHistoryRetention(days),
    onSuccess: (setting) => client.setQueryData(KEY, setting),
  });
}

/** Conta (`dryRun`) ou encurta. Encurtar muda os eventos gravados: tudo o que está em cache é relido. */
export function useShortenHistory() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ days, dryRun }: { days: number; dryRun: boolean }) => ({ ...await api.shortenHistory(days, dryRun), days }),
    onSuccess: (report) => (report.dry_run ? undefined : client.invalidateQueries()),
  });
}
