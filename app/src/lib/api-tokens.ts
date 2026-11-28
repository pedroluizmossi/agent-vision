// Tokens com escopo da API (Configurações → Tokens da API). Só o token mestre alcança estas rotas, e o
// barramento não avisa quando um token muda: a lista é relida pelas mutações daqui.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";
import { scopeKey } from "@/lib/plugins";

const KEY = ["api-tokens"] as const;

/**
 * Os escopos que o daemon conhece, na ordem de `crates/daemon/src/scopes.rs` (`ALL`). A descrição de cada
 * um é a mesma da tela de plugins (`scopeKey`).
 */
export const API_SCOPES = [
  "tasks:read",
  "tasks:write",
  "tasks:delete",
  "worktrees:write",
  "projects:read",
  "projects:write",
  "presets:read",
  "presets:write",
  "events:read",
  "work_items:read",
  "work_items:write",
  "stats:read",
] as const;

export { scopeKey };

/** Escopos que deixam criar ou continuar tarefas, ou seja, executar agents. */
export function runsAgents(scope: string): boolean {
  return scope === "tasks:write";
}

export function useApiTokens() {
  return useQuery({ queryKey: KEY, queryFn: api.tokens, retry: false });
}

/** Cria e relê a lista; o valor do token só volta no resultado da mutação, nunca vai para o cache. */
export function useCreateApiToken() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, scopes }: { name: string; scopes: string[] }) => api.createToken(name, scopes),
    onSettled: () => void qc.invalidateQueries({ queryKey: KEY }),
  });
}

export function useRevokeApiToken() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.revokeToken(id),
    onSettled: () => void qc.invalidateQueries({ queryKey: KEY }),
  });
}
