import { useQuery } from "@tanstack/react-query";
import { api, type UsageHistoryScope } from "@/api";
import type { Origin } from "@/lib/origin";

/** O recorte do histórico durável da tela Uso: do começo do dia, `days - 1` dias atrás, até agora. */
export function usageHistoryRange(source: UsageHistoryScope["source"], days: number, origin?: Origin): () => UsageHistoryScope {
  const start = new Date();
  start.setDate(start.getDate() - (days - 1));
  start.setHours(0, 0, 0, 0);
  const from = start.toISOString();
  return () => ({ source, from, to: new Date().toISOString(), ...(origin && { origin }) });
}

/** Cobertura, entregas e gasto por item planejado; uma consulta só para os blocos da tela Uso. */
export function useUsageHistorySummary(source: UsageHistoryScope["source"], days: number, origin?: Origin, enabled = true) {
  const range = usageHistoryRange(source, days, origin);
  const { from } = range();
  const query = useQuery({
    queryKey: ["usage-history", source, from, origin],
    queryFn: () => api.usageHistorySummary(range()),
    enabled,
  });
  return { query, range };
}
