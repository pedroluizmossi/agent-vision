import { QueryClient, queryOptions, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type ContinuousPolicy, type IntegrationProvider, type IntegrationSettings, type Project, type ProjectDefaults } from "@/api";
import { itemHome } from "@/lib/work-item-sources";
import { type ItemSource } from "@/lib/work-items";
import { keys } from "./cache";

export function useProjects() {
  return useQuery({ queryKey: keys.projects, queryFn: api.projects });
}

// O git muda por fora do daemon (agents, editor, terminal): relê de tempos em tempos e ao focar.
// `live` desligado (projeto recolhido) lê uma vez e para de atualizar sozinho.
export function useProjectGit(projectId: string | undefined, live = true) {
  return useQuery({
    queryKey: keys.git(projectId ?? ""),
    queryFn: () => api.projectGit(projectId!),
    enabled: !!projectId,
    staleTime: 10_000,
    refetchInterval: live ? 30_000 : false,
    refetchOnWindowFocus: live,
    retry: false,
  });
}

/** Fontes de itens do projeto: GitHub pelo remote, Azure DevOps pela configuração ou pelo remote. */
export const projectIntegrationsQuery = (projectId: string) =>
  queryOptions({
    queryKey: keys.integrations(projectId),
    queryFn: () => api.projectIntegrations(projectId),
    staleTime: 5 * 60_000,
    retry: false,
  });

export function useProjectIntegrations(projectId: string | undefined) {
  return useQuery({ ...projectIntegrationsQuery(projectId ?? ""), enabled: !!projectId });
}

/** Filtros que trocam os da configuração só na consulta (janela Work Items). */
export type WorkItemFilters = { mine?: boolean; sprint?: boolean };

/** Issues ou work items abertos. O daemon guarda cada busca por um minuto. */
export function useWorkItems(
  projectId: string,
  provider: IntegrationProvider,
  q: string,
  enabled: boolean,
  filters: WorkItemFilters = {},
) {
  return useQuery({
    queryKey: keys.workItems(projectId, provider, q, filters),
    queryFn: ({ signal }) => api.workItems(projectId, provider, q, signal, filters),
    enabled,
    // A vigia do daemon avisa o que mudou (`lib/work-watch.ts`); a lista antiga fica na tela enquanto relê.
    staleTime: 5 * 60_000,
    gcTime: 30 * 60_000,
    retry: false,
    placeholderData: (previous) => previous,
  });
}

/** Lista e item de novo direto da CLI, sem a cópia de um minuto do daemon. */
export function useRefreshWorkItems() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ projectId, provider, q, filters }: {
      projectId: string;
      provider: IntegrationProvider;
      q: string;
      filters: WorkItemFilters;
    }) => api.workItems(projectId, provider, q, undefined, { ...filters, refresh: true }),
    onSuccess: (items, { projectId, provider, q, filters }) => {
      qc.setQueryData(keys.workItems(projectId, provider, q, filters), items);
      void qc.invalidateQueries({ queryKey: ["work-item", projectId, provider] });
    },
  });
}

/**
 * Tarefas que saíram dos itens `ids` ou os citam, em qualquer projeto: vários usam o mesmo board, e a tarefa
 * costuma rodar noutro. Uma fonte de plugin não tem endereço que diga isso e fica no projeto. O WebSocket mantém as que já estão aqui (ver
 * `upsertTask`); uma tarefa nova de um item faz a consulta rodar de novo.
 */
export const sourceTasksQuery = (projectId: string, source: ItemSource | undefined, ids: readonly string[]) => {
  const provider = source?.provider ?? "";
  const scope = source && itemHome(provider, source.url) ? { source_home: source.url } : { project: projectId };
  return queryOptions({
    queryKey: keys.sourceTasks(projectId, provider, ids),
    queryFn: () => api.tasks(500, undefined, { ...scope, source: provider, source_ids: [...ids], source_related: true }),
    enabled: source !== undefined && ids.length > 0,
    staleTime: 60_000,
  });
};

export function useSourceTasks(projectId: string, source: ItemSource | undefined, ids: readonly string[]) {
  return useQuery({ ...sourceTasksQuery(projectId, source, ids), placeholderData: (previous) => previous });
}

export const workItemQuery = (projectId: string, provider: IntegrationProvider, id: string) =>
  queryOptions({
    queryKey: keys.workItem(projectId, provider, id),
    queryFn: () => api.workItem(projectId, provider, id),
    // Abrir o item lê ele de novo na fonte; o que estava guardado fica na tela até chegar.
    staleTime: 0,
    gcTime: 30 * 60_000,
    retry: false,
  });

/** Estados para os quais o item pode ir (só busca com `enabled`: o menu aberto). */
export function useWorkItemStates(projectId: string, provider: IntegrationProvider, id: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.workItemStates(projectId, provider, id),
    queryFn: () => api.workItemStates(projectId, provider, id),
    enabled,
    staleTime: 30_000,
    retry: false,
  });
}

/**
 * Muda o estado do item na origem e relê o item, os estados e as listas da fonte no projeto (o daemon
 * descarta as listas guardadas; o item pode mudar de coluna ou sair dela).
 */
export function useSetWorkItemState() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ projectId, provider, id, state }: {
      projectId: string;
      provider: IntegrationProvider;
      id: string;
      state: string;
    }) => api.setWorkItemState(projectId, provider, id, state),
    onSettled: (_data, _error, { projectId, provider, id }) => {
      void qc.invalidateQueries({ queryKey: keys.workItem(projectId, provider, id) });
      void qc.invalidateQueries({ queryKey: keys.workItemStates(projectId, provider, id) });
      void qc.invalidateQueries({ queryKey: ["work-items", projectId, provider] });
    },
  });
}

/** Configuração das integrações (tela de configurações) e onde estão `gh` e `az`. */
export function useIntegrationSettings(enabled: boolean) {
  return useQuery({ queryKey: keys.integrationSettings, queryFn: api.integrationSettings, enabled, retry: false });
}

export function useSaveIntegrationSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (settings: IntegrationSettings) => api.saveIntegrationSettings(settings),
    onSuccess: (settings) => {
      // O formulário volta a mostrar o cache ao salvar: com o valor gravado já nele, não pisca o antigo até o
      // refetch (e uma edição nesse intervalo não parte do valor velho).
      qc.setQueryData<Awaited<ReturnType<typeof api.integrationSettings>>>(keys.integrationSettings, (old) => old && { ...old, settings });
      void qc.invalidateQueries({ queryKey: keys.integrationSettings });
      // As fontes e as listas dos projetos dependem da configuração.
      void qc.invalidateQueries({ queryKey: ["integrations"] });
      qc.removeQueries({ queryKey: ["work-items"] });
    },
  });
}

export function invalidateProjects(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: ["workspaces"] });
  void qc.invalidateQueries({ queryKey: ["scoped"] });
  void qc.invalidateQueries({ queryKey: ["local-session-search"] });
  void qc.invalidateQueries({ queryKey: ["board"] });
  void qc.invalidateQueries({ queryKey: ["board-counts"] });
  void qc.invalidateQueries({ queryKey: keys.counts });
  void qc.cancelQueries({ queryKey: keys.githubStatus }).then(() => qc.invalidateQueries({ queryKey: keys.githubStatus }));
  // A pasta que virou projeto sai das sugestões do assistente.
  void qc.invalidateQueries({ queryKey: keys.sessionFolders });
  return qc.invalidateQueries({ queryKey: keys.projects });
}

/** Subpastas de uma pasta do host para o navegador de **Adicionar projeto**; só lê enquanto o seletor está aberto. */
export function useDirectoryListing(path: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.directories(path),
    queryFn: () => api.browseDirectories(path || undefined),
    enabled,
    staleTime: 30_000,
    retry: false,
  });
}

export function useAddProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (path: string) => api.addProject(path),
    onSuccess: () => invalidateProjects(qc),
  });
}

/** Cadastra várias pastas, uma por vez; a que falha não impede as outras. */
export function useAddProjects() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (paths: string[]) => {
      const added: Project[] = [];
      const failed: { path: string; message: string }[] = [];
      for (const path of paths) {
        try {
          added.push(await api.addProject(path));
        } catch (e) {
          failed.push({ path, message: e instanceof Error ? e.message : String(e) });
        }
      }
      return { added, failed };
    },
    onSettled: () => invalidateProjects(qc),
  });
}

/** Procura projetos dentro de uma pasta, a pedido. */
export function useDiscoverProjects() {
  return useMutation({ mutationFn: (path: string) => api.discoverProjects(path) });
}

export function useUpdateProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: { id: string; name?: string; instructions?: string; defaults?: ProjectDefaults; connections?: string[]; skills?: string[] }) =>
      api.updateProject(id, body),
    onSuccess: () => invalidateProjects(qc),
  });
}

/** Escolhe a suíte de verificação das entregas do projeto (`null` desliga). */
export function useSetProjectCheck() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, check, command }: { id: string; check: string | null; command?: string }) =>
      api.setProjectCheck(id, check, command),
    onSuccess: () => invalidateProjects(qc),
  });
}

/** Trabalho contínuo do projeto. Relê de tempos em tempos: as decisões mudam com a hora e com o que o relógio abre. */
export function useContinuousWork(id: string) {
  return useQuery({
    queryKey: ["continuous-work", id],
    queryFn: () => api.continuousWork(id),
    refetchInterval: 15_000,
    placeholderData: (previous) => previous,
  });
}

export function useSetContinuousWork(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (policy: ContinuousPolicy) => api.setContinuousWork(id, policy),
    onSuccess: (state) => qc.setQueryData(["continuous-work", id], state),
  });
}

export function useRemoveProject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, files }: { id: string; files?: boolean }) => api.removeProject(id, files),
    onSuccess: () => invalidateProjects(qc),
  });
}
