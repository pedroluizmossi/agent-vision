// Tokens com escopo da API (Configurações → Tokens da API). Só o token mestre alcança estas rotas, e o
// barramento não avisa quando um token muda: a lista é relida pelas mutações daqui.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api";
import { scopeKey, scopeLabel, useApiScopes } from "@/lib/plugins";

const KEY = ["api-tokens"] as const;

// Os escopos vêm do daemon (`useApiScopes`, `GET /api/scopes`), na ordem dele; a descrição é a mesma da tela
// de plugins (`scopeLabel`).
export { scopeKey, scopeLabel, useApiScopes };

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

/** Revogar roda no `ApiTokenActionHost`; o painel lê a recusa daqui, abaixo da lista. */
export const REVOKE_TOKEN_KEY = ["api-token-revoke"] as const;

export function useRevokeApiToken() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: REVOKE_TOKEN_KEY,
    mutationFn: (id: string) => api.revokeToken(id),
    onSettled: () => void qc.invalidateQueries({ queryKey: KEY }),
  });
}
