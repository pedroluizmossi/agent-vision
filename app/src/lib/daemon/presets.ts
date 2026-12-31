import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type PresetInput } from "@/api";
import { keys } from "./cache";

export function useFavoritePrompts() {
  return useQuery({ queryKey: keys.favorites, queryFn: () => api.favoritePrompts() });
}

/** Troca a lista inteira de prompts favoritos (o daemon normaliza e devolve). */
export function useSetFavoritePrompts() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (list: string[]) => api.setFavoritePrompts(list),
    onSuccess: (list) => qc.setQueryData(keys.favorites, list),
  });
}

/** Tarefas e custo por preset nos últimos `days` dias. */
export function usePresetUsage(days: number, enabled = true) {
  return useQuery({ queryKey: ["preset-usage", days], queryFn: () => api.presetUsage(days), enabled, staleTime: 60_000 });
}

export function usePresets() {
  return useQuery({ queryKey: keys.presets, queryFn: () => api.presets() });
}

/** Cria (sem `id`) ou atualiza um preset. */
export function useSavePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: PresetInput }) =>
      id ? api.updatePreset(id, input) : api.createPreset(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.presets }),
  });
}

export function useDeletePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deletePreset(id),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.presets });
      // O agendamento que o usava perde o preset.
      void qc.invalidateQueries({ queryKey: keys.schedules });
    },
  });
}

/** Cria uma cópia do preset no daemon ("<nome> (cópia)") e a põe no cache. */
export function useDuplicatePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.duplicatePreset(id),
    onSuccess: (copy) => {
      qc.setQueryData(keys.presets, (list: (typeof copy)[] | undefined) => (list ? [...list, copy] : list));
      void qc.invalidateQueries({ queryKey: keys.presets });
    },
  });
}
