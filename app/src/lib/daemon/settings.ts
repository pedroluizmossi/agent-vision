import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type Autonomy } from "@/api";
import type { BlockedModels, ClaudeAccountsSetting, LabelRule, MemorySettings, RuleOwner } from "@/api";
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

/** As regras do usuário, de todos os donos (ADRs 0108 e 0115). */
export function useAgentPreferences() {
  return useQuery({ queryKey: AGENT_PREFERENCES, queryFn: () => api.preferences() });
}

/** Muda a preferência `id`, ou guarda uma nova. */
export function useSaveAgentPreference() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, text, owner, said, task_id }: { id?: string; text: string; owner?: RuleOwner; said?: string; task_id?: string }) =>
      id ? api.editPreference(id, { text, owner }) : api.addPreference({ text, owner, said, task_id }),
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

// Sob a mesma chave das regras: o `preferences_changed` relê as três.
const RULE_SUGGESTIONS = [...AGENT_PREFERENCES, "suggestions"];
const MEMORY_SETTINGS = [...AGENT_PREFERENCES, "memory"];

/** As regras que os agents sugeriram, da mais nova para a mais antiga. */
export function useRuleSuggestions() {
  return useQuery({ queryKey: RULE_SUGGESTIONS, queryFn: () => api.ruleSuggestions() });
}

/** Guarda a sugestão como regra, com o texto ou o dono trocados se vierem. */
export function useAcceptRule() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, text, owner }: { id: string; text?: string; owner?: RuleOwner }) => api.acceptRule(id, { text, owner }),
    onSuccess: () => qc.invalidateQueries({ queryKey: AGENT_PREFERENCES }),
  });
}

/** Descarta a sugestão: o mesmo texto não volta. */
export function useDismissRule() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.dismissRule(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: RULE_SUGGESTIONS }),
  });
}

export function useMemorySettings() {
  return useQuery({ queryKey: MEMORY_SETTINGS, queryFn: () => api.memorySettings() });
}

export function useSaveMemorySettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (settings: MemorySettings) => api.saveMemorySettings(settings),
    onSuccess: (settings) => qc.setQueryData(MEMORY_SETTINGS, settings),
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
