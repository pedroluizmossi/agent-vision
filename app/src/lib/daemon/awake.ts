// Não deixar o computador dormir com um agent trabalhando (`crates/core/src/awake.rs`).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type AwakeSettings } from "@/api";

const KEY = ["awake"] as const;

/** O estado muda sozinho com as tarefas e a energia, sem aviso no barramento: relê enquanto a tela está aberta. */
export const useAwake = () => useQuery({ queryKey: KEY, queryFn: api.awake, retry: false, refetchInterval: 5000 });

export function useSaveAwake() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (settings: AwakeSettings) => {
      // Uma leitura em andamento traria a escolha antiga por cima da nova.
      await client.cancelQueries({ queryKey: KEY });
      return api.saveAwake(settings);
    },
    onSuccess: (status) => client.setQueryData(KEY, status),
  });
}
