import { useQuery } from "@tanstack/react-query";
import { api, type UsageHistoryScope } from "@/api";

/** O recorte do histórico durável da tela Uso: do começo do dia, `days - 1` dias atrás, até agora. */
export function usageHistoryRange(source: UsageHistoryScope["source"], days: number): () => UsageHistoryScope {
  const start = new Date();
  start.setDate(start.getDate() - (days - 1));
  start.setHours(0, 0, 0, 0);
  const from = start.toISOString();
  return () => ({ source, from, to: new Date().toISOString() });
}

/** Cobertura, entregas e gasto por item planejado; uma consulta só para os blocos da tela Uso. */
export function useUsageHistorySummary(source: UsageHistoryScope["source"], days: number, enabled = true) {
  const range = usageHistoryRange(source, days);
  const { from } = range();
  const query = useQuery({
    queryKey: ["usage-history", source, from],
    queryFn: () => api.usageHistorySummary(range()),
    enabled,
  });
  return { query, range };
}
