import { useMutationState, type MutationState } from "@tanstack/react-query";

/**
 * O estado das mutações de uma chave, lido do cache do Query por quem não as dispara. As ações do catálogo rodam no
 * host do shell; o cartão do recurso continua mostrando a recusa do daemon e se há um pedido em andamento.
 */
export function useLastMutation(key: readonly unknown[], match: (variables: unknown) => boolean = () => true):
  MutationState | undefined {
  return useMutationState({
    filters: { mutationKey: key, predicate: (m) => match(m.state.variables) },
    select: (m) => m.state as MutationState,
  }).at(-1);
}

/** O erro da última mutação da chave para o alvo, se ela falhou. */
export function useLastError(key: readonly unknown[], match?: (variables: unknown) => boolean): Error | null {
  const last = useLastMutation(key, match);
  return last?.status === "error" && last.error instanceof Error ? last.error : null;
}

/** As variáveis das mutações da chave em andamento. */
export function usePendingVariables(key: readonly unknown[]): unknown[] {
  return useMutationState({ filters: { mutationKey: key, status: "pending" }, select: (m) => m.state.variables });
}
