// O cofre de segredos: o daemon guarda o valor no chaveiro do sistema e devolve só os nomes, onde cada um é usado
// e se tem valor. O app manda o valor uma vez (ao definir) e nunca o recebe de volta; a mutação não guarda o
// valor depois de terminar (`gcTime: 0` e `reset` em quem chama).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";

export const VAULT_KEY = ["vault"] as const;

export function useVault(enabled = true) {
  return useQuery({ queryKey: VAULT_KEY, queryFn: api.vault, enabled, retry: false, staleTime: 0, refetchOnWindowFocus: false });
}

export function useSetVaultSecret() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, value, confirmName }: { name: string; value: string; confirmName: string }) =>
      api.setVaultSecret(name, value, confirmName),
    gcTime: 0,
    onSuccess: () => void qc.invalidateQueries({ queryKey: VAULT_KEY }),
  });
}

export function useDeleteVaultSecret() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => api.deleteVaultSecret(name),
    onSuccess: () => void qc.invalidateQueries({ queryKey: VAULT_KEY }),
  });
}

/** O histórico de um nome (ação e hora). Relido ao abrir e depois de definir ou apagar. */
export function useVaultHistory(name: string | null) {
  return useQuery({
    queryKey: [...VAULT_KEY, "history", name],
    queryFn: () => api.vaultHistory(name ?? "").then((r) => r.events),
    enabled: name !== null,
    retry: false,
    staleTime: 0,
  });
}
