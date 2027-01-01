import { queryOptions, useMutation, useQueries, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
import { api, type AgentInfo, type AgentKind, type AgentLogin, type Feature, type SystemInfo } from "@/api";
import { catalogName } from "@/lib/model-variants";
import { keys } from "./cache";

/** O daemon anota o que cada conferência encontrou: quem mostra a lista de problemas a relê, tenha ela dado certo ou não. */
async function noted<T>(client: QueryClient, check: Promise<T>) {
  try {
    return await check;
  } finally {
    void client.invalidateQueries({ queryKey: keys.problems });
  }
}

export const agentsQuery = queryOptions({ queryKey: keys.agents, queryFn: () => api.agents() });

export function useAgents() {
  return useQuery(agentsQuery);
}

/** Se a CLI atende um recurso neste daemon (`docs/referencia/paridade-entre-clis.md`). Pergunte por aqui, não por qual é a CLI. */
export function useAgentFeature() {
  const agents = useAgents().data;
  return useCallback((agent: AgentKind, feature: Feature) => !!agents?.find((a) => a.kind === agent)?.features?.includes(feature), [agents]);
}

/** As suítes fixas que o daemon roda para conferir as entregas (`check_suites` de `GET /api/system`). A lista
 * é do daemon: o app só mostra. */
export function useCheckSuites() {
  const { data } = useQuery({ queryKey: ["system"], queryFn: () => api.system(), retry: false, staleTime: Infinity });
  return data?.check_suites ?? [];
}

/** O shell que roda os comandos dos serviços (`shell` e `shell_kind` de `GET /api/system`); não muda com o
 * daemon no ar, então é lido uma vez. */
export function useDaemonShell(enabled = true) {
  const { data } = useQuery({ queryKey: ["system"], queryFn: () => api.system(), enabled, retry: false, staleTime: Infinity });
  return data?.shell_kind ? { program: data.shell ?? "", kind: data.shell_kind } : undefined;
}

/**
 * Como o daemon está rodando (`GET /system`). Quase nada ali muda com o daemon no ar: lê quando a tela abre,
 * quando algo invalida (o WebSocket que reconecta, uma configuração salva) e no "Verificar novamente". O que
 * muda a toda hora vem de `useHealth`.
 */
export function useSystem(enabled: boolean) {
  return useQuery({
    queryKey: ["system"],
    queryFn: () => api.system(),
    enabled,
    retry: false,
    staleTime: Infinity,
    refetchOnMount: "always",
  });
}

/** Muda os limites de subtarefas. O valor em uso fica no cache de `GET /system`, que as outras janelas releem pelo barramento. */
export function useSaveSubtaskLimits() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.saveSubtaskLimits,
    onSuccess: (saved) => qc.setQueryData<SystemInfo>(["system"], (info) => info && {
      ...info,
      subtask_limits: saved,
      limits: {
        ...info.limits,
        max_active: saved.max_active.value,
        max_depth: saved.max_depth.value,
        max_tree_tasks: saved.max_tree_tasks.value,
        max_watches: saved.max_watches?.value,
        max_finding_wakes: saved.max_finding_wakes?.value,
      },
    }),
  });
}

/** Liga ou desliga os painéis montados pelo agent, para todo o sistema. */
export function useSavePanels() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.savePanels,
    onSuccess: ({ enabled }) => qc.setQueryData<SystemInfo>(["system"], (info) => info && { ...info, panels: enabled }),
  });
}

/** Intervalo da saúde (tarefas, ouvintes, gasto) enquanto a aba Sistema está aberta. */
export const HEALTH_INTERVAL = 5000;

/** Saúde do daemon para a aba Sistema; relê enquanto ela estiver aberta. */
export function useHealth(enabled: boolean) {
  return useQuery({ queryKey: ["health"], queryFn: () => api.health(), enabled, retry: false, refetchInterval: HEALTH_INTERVAL });
}

/** Confere as CLIs dos plugins e o editor de verdade (chama cada uma): só quando a aba abre ou ao pedir. */
export function useSystemTools(enabled: boolean) {
  return useQuery({ queryKey: ["system-tools"], queryFn: ({ client }) => noted(client, api.systemTools()), enabled, retry: false, staleTime: 5 * 60_000 });
}

/** Os programas que o assistente de configuração confere antes de dizer como instalar uma CLI. */
export function useSetupTools() {
  return useQuery({ queryKey: ["setup-tools"], queryFn: api.setupTools, retry: false });
}

/** Nome amigável de um modelo, se o catálogo da CLI já estiver em cache (não dispara a consulta). */
export function useModelName(kind: AgentKind, id: string | null | undefined, account?: string | null) {
  const { data } = useModels(kind, false, account);
  return id ? catalogName(data, id) : undefined;
}

const modelsQuery = (kind: AgentKind, account: string | null) =>
  queryOptions({
    // Cada conta do Claude Code pode ter os seus modelos.
    queryKey: account ? ["models", kind, account] : ["models", kind],
    // Sem `signal`: com ele, o menu que fecha (ou o StrictMode, que remonta) no meio da carga a cancela, e o
    // trabalho da CLI se perde.
    queryFn: () => (account ? api.models(kind, account) : api.models(kind)),
    // O daemon guarda o catálogo por 10 minutos; aqui basta não repetir a consulta à toa.
    staleTime: 5 * 60_000,
    // Buscar de novo abre a CLI (até uns 2 s): o catálogo velho fica e aparece na hora enquanto o novo vem.
    gcTime: Infinity,
    retry: false,
  });

/** A conta principal é a que o daemon consulta sem conta: um catálogo só para as duas formas. */
const catalogAccount = (agents: AgentInfo[] | undefined, kind: AgentKind, account?: string | null) =>
  account && account !== agents?.find((a) => a.kind === kind)?.accounts?.[0]?.name ? account : null;

export function useModels(kind: AgentKind, enabled: boolean, account?: string | null) {
  const agents = useQuery({ ...agentsQuery, enabled: !!account }).data;
  return useQuery({ ...modelsQuery(kind, catalogAccount(agents, kind, account)), enabled: enabled && (!account || !!agents) });
}

/** Adianta o catálogo de modelos de uma CLI; não faz nada se ele já estiver em dia. */
export function usePrefetchModels() {
  const qc = useQueryClient();
  return (kind: AgentKind, account?: string | null) =>
    void qc.prefetchQuery(modelsQuery(kind, catalogAccount(qc.getQueryData(agentsQuery.queryKey), kind, account)));
}

const agentVersionQuery = (kind: AgentKind) =>
  queryOptions({
    queryKey: ["agent-version", kind],
    queryFn: ({ client }) => noted(client, api.agentVersion(kind)),
    staleTime: 10 * 60_000,
    retryOnMount: false,
    retry: false,
  });

/** Versão da CLI (`--version`); só consulta quando `enabled`, porque abre o processo. */
export function useAgentVersion(kind: AgentKind, enabled: boolean) {
  return useQuery({ ...agentVersionQuery(kind), enabled });
}

/** As versões de várias CLIs pelo mesmo cache de `useAgentVersion` (passe só as instaladas). */
export function useAgentVersions(kinds: readonly AgentKind[], enabled: boolean) {
  const results = useQueries({ queries: kinds.map((kind) => ({ ...agentVersionQuery(kind), enabled })) });
  return {
    versions: Object.fromEntries(kinds.flatMap((kind, i) => (results[i]?.data ? [[kind, results[i].data.version]] : []))) as Partial<Record<AgentKind, string>>,
    errors: kinds.filter((_, i) => results[i]?.isError),
  };
}

/** Pede `--version` de novo, sem cache no daemon; o erro fica no estado da consulta. */
export function recheckAgentVersion(qc: QueryClient, kind: AgentKind) {
  return qc
    .fetchQuery({ queryKey: ["agent-version", kind], queryFn: () => noted(qc, api.agentVersion(kind, true)), staleTime: 0 })
    .then(() => undefined, () => undefined);
}

/**
 * Login da CLI pelo comando de status dela (`GET /api/agents/{kind}/login`). Abre processos: só consulta
 * quando `enabled` (os passos do assistente) e fica no cache; outro passo que pergunta de novo usa a mesma
 * resposta. "Conferir de novo" (passo CLIs) busca de novo com `staleTime: 0`.
 */
export const agentLoginQuery = (kind: AgentKind) =>
  queryOptions({ queryKey: ["agent-login", kind], queryFn: ({ client }) => noted(client, api.agentLogin(kind)), retry: false, staleTime: 5 * 60_000 });

export function useAgentLogin(kind: AgentKind, enabled: boolean) {
  return useQuery({ ...agentLoginQuery(kind), enabled });
}

/**
 * O login de várias CLIs de uma vez, pelo mesmo cache de `useAgentLogin` (passe só as que têm a CLI).
 * `settled`: todas responderam, com login conferido ou com erro.
 */
export function useAgentLogins(kinds: readonly AgentKind[]): { logins: Partial<Record<AgentKind, AgentLogin>>; settled: boolean } {
  const results = useQueries({ queries: kinds.map((kind) => agentLoginQuery(kind)) });
  return {
    logins: Object.fromEntries(kinds.flatMap((kind, i) => (results[i]?.data ? [[kind, results[i].data]] : []))),
    settled: results.every((result) => !result.isPending),
  };
}

/** Pastas com sessões das CLIs que ainda não são projetos; só quando `enabled` (o passo Projeto do assistente). */
export function useSessionFolders(enabled: boolean) {
  return useQuery({ queryKey: keys.sessionFolders, queryFn: api.sessionFolders, enabled, retry: false });
}

/** Índice de arquivos do projeto para o `@arquivo` do prompt; só carrega quando `enabled`. */
export function useProjectFileIndex(projectId: string | undefined, enabled: boolean) {
  return useQuery({
    queryKey: ["file-index", projectId ?? ""],
    queryFn: () => api.projectFileIndex(projectId!),
    enabled: enabled && !!projectId,
    staleTime: 30_000,
  });
}
