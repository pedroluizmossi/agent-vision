import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type EstimateQuery, type TaskEstimate } from "@/api";

/** Abaixo disso a estimativa não aparece: poucas tarefas não dizem nada. */
export const MIN_ESTIMATE_SAMPLES = 3;
/** Espera depois da última mudança no formulário antes de pedir a estimativa. */
export const ESTIMATE_DEBOUNCE_MS = 300;

/** O mesmo valor, só depois de `ms` sem mudar. Compara pelo JSON, então objetos novos iguais não reiniciam a espera. */
function useDebounced<T>(value: T, ms: number): T {
  const key = JSON.stringify(value);
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(JSON.parse(key) as T), ms);
    return () => clearTimeout(timer);
  }, [key, ms]);
  return debounced;
}

/** Custo e duração típicos das tarefas parecidas (`GET /api/stats/estimate`). `null` sem amostras suficientes. */
export function useEstimate(query: EstimateQuery, enabled = true): TaskEstimate | null {
  const debounced = useDebounced(
    {
      agent: query.agent || null,
      model: query.model?.trim() || null,
      preset_id: query.preset_id || null,
      project: query.project || null,
    },
    ESTIMATE_DEBOUNCE_MS,
  );
  const { data } = useQuery({
    queryKey: ["estimate", debounced],
    queryFn: () => api.estimate(debounced),
    enabled: enabled && (debounced.agent != null || debounced.preset_id != null),
    staleTime: 60_000,
    retry: false,
  });
  return enabled && data && data.samples >= MIN_ESTIMATE_SAMPLES ? data : null;
}
