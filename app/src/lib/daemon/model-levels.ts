// Níveis de modelo (ADR 0051): em que CLI, modelo e esforço roda o leve, o médio e o forte.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type ModelLevel, type ModelLevels } from "@/api";

const KEY = ["model-levels"] as const;
export const MODEL_LEVELS: readonly ModelLevel[] = ["light", "standard", "strong"];

export const useModelLevels = () => useQuery({ queryKey: KEY, queryFn: api.modelLevels, retry: false });

export function useSaveModelLevels() {
  const client = useQueryClient();
  return useMutation({ mutationFn: (levels: ModelLevels) => api.saveModelLevels(levels), onSuccess: (levels) => client.setQueryData(KEY, levels) });
}
