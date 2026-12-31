import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type Autonomy } from "@/api";
import type { BlockedModels, ClaudeAccountsSetting, LabelRule } from "@/api";
import type { CacheTtl } from "@/api";

/** Contas do Claude Code em uso (pastas de configuração), guardadas no daemon. */
export function useClaudeAccounts(enabled = true) {
  return useQuery({ queryKey: ["claude-accounts"], queryFn: () => api.claudeAccounts(), enabled });
}

/** Troca as contas: a lista de agents (Delegar), os limites, as sessões e o uso mudam junto. */
export function useSetClaudeAccounts() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (setting: ClaudeAccountsSetting) => api.setClaudeAccounts(setting),
    onSuccess: (accounts) => {
      qc.setQueryData(["claude-accounts"], accounts);
      // As sessões da conta que saiu somem do índice já; as da conta nova chegam pela releitura.
      for (const key of ["agents", "limits", "system", "problems", "usage", "hour-activity", "tool-usage", "session-stats", "session-stat", "local-sessions", "active-sessions", "comms", "run-choice"]) {
        void qc.invalidateQueries({ queryKey: [key] });
      }
    },
  });
}

/** Liga ou desliga o repasse dos limites do plano pelo statusline de uma conta do Claude Code. */
export function useSetClaudeStatusline() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ account, on }: { account: string; on: boolean }) => api.setClaudeStatusline(account, on),
    onSuccess: (accounts) => qc.setQueryData(["claude-accounts"], accounts),
  });
}

/** Escolhe o prazo do cache de prompt de uma conta do Claude Code (`null`: o padrão do Claude Code). */
export function useSetClaudeCacheTtl() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ account, ttl }: { account: string; ttl: CacheTtl | null }) => api.setClaudeCacheTtl(account, ttl),
    onSuccess: (accounts) => qc.setQueryData(["claude-accounts"], accounts),
  });
}

/** O teto da delegação pelos terminais em cada projeto. */
export function useTerminalDelegation() {
  return useQuery({ queryKey: ["terminal-delegation"], queryFn: () => api.terminalDelegation() });
}

export function useSetTerminalDelegation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ project, autonomy }: { project: string; autonomy: Autonomy | null }) => api.setTerminalDelegation(project, autonomy),
    onSuccess: (all) => qc.setQueryData(["terminal-delegation"], all),
  });
}

const AGENT_PREFERENCES = ["agent-preferences"];

/** O que o usuário quer de todo agent, em toda tarefa nova (ADR 0108). */
export function useAgentPreferences() {
  return useQuery({ queryKey: AGENT_PREFERENCES, queryFn: () => api.preferences() });
}

/** Muda a preferência `id`, ou guarda uma nova. */
export function useSaveAgentPreference() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, text }: { id?: string; text: string }) => (id ? api.editPreference(id, text) : api.addPreference(text)),
    onSuccess: () => qc.invalidateQueries({ queryKey: AGENT_PREFERENCES }),
  });
}

export function useRemoveAgentPreference() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.removePreference(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: AGENT_PREFERENCES }),
  });
}

/** Os modelos bloqueados (`GET /api/blocked-models`). */
export function useBlockedModels(enabled = true) {
  return useQuery({ queryKey: ["blocked-models"], queryFn: () => api.blockedModels(), enabled });
}

/** Troca a lista de bloqueados; os catálogos são relidos, porque a marca `blocked` vem neles. */
export function useSetBlockedModels() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (blocked: BlockedModels) => api.setBlockedModels(blocked),
    onSuccess: (blocked) => {
      qc.setQueryData(["blocked-models"], blocked);
      void qc.invalidateQueries({ queryKey: ["models"] });
    },
  });
}

/** Regras de etiqueta automática, guardadas no daemon. */
export function useLabelRules() {
  return useQuery({ queryKey: ["label-rules"], queryFn: () => api.labelRules() });
}

/** Troca a lista inteira de regras (o daemon valida e devolve normalizada). */
export function useSetLabelRules() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (rules: LabelRule[]) => api.setLabelRules(rules),
    onSuccess: (rules) => qc.setQueryData(["label-rules"], rules),
  });
}
