import {
  queryOptions,
  useMutation,
  useMutationState,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { api, type ProcessUsage, type Service, type ServiceInput, type ServicePrefs, type ServiceStatus, type TaskService } from "@/api";
import { bytes, percent } from "@/lib/format";

/**
 * Serviços (a janela Serviços): configurações de execução por projeto, rodadas pelo daemon. A lista
 * vem de `GET /services`; o aviso `services_changed` do WebSocket só invalida este cache e o das escolhas.
 */
export const SERVICES_KEY = ["services"] as const;
/** O que cada projeto escolheu mostrar. O agent também muda: uma cópia velha gravada de volta apagaria o que ele cadastrou. */
export const SERVICE_PREFS_KEY = ["service-prefs"] as const;

const suggestionsKey = (projectId: string | null) => ["service-suggestions", projectId] as const;

export async function invalidateServiceSuggestions(qc: QueryClient, projectId: string) {
  const query = { queryKey: suggestionsKey(projectId), exact: true };
  // Uma primeira leitura ainda em voo também pode ter visto o estado anterior.
  await qc.cancelQueries(query);
  return qc.invalidateQueries(query);
}

export const servicesQuery = queryOptions({
  queryKey: SERVICES_KEY,
  queryFn: () => api.services(),
  staleTime: 5_000,
});

export function useServices(enabled = true) {
  return useQuery({ ...servicesQuery, enabled });
}

/** Sem escolha gravada: aparecem todos, e as conversas cadastram. O mesmo padrão do daemon. */
const DEFAULT_PREFS: ServicePrefs = { shown: null, create: true };

/** O que o projeto escolheu sobre os serviços (ADR 0082); `null` enquanto não carrega. */
export function useServicePrefs(projectId: string | null | undefined) {
  const query = useQuery({ queryKey: SERVICE_PREFS_KEY, queryFn: () => api.servicePrefs(), enabled: !!projectId, retry: false });
  return { ...query, prefs: query.data && projectId ? query.data[projectId] ?? DEFAULT_PREFS : null };
}

export function useSetServicePrefs() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ project, prefs }: { project: string; prefs: ServicePrefs }) => api.setServicePrefs(project, prefs),
    onSuccess: (all) => qc.setQueryData(SERVICE_PREFS_KEY, all),
  });
}

/** Intervalo entre pedidos de `GET /usage` enquanto alguém mostra o consumo. */
export const USAGE_INTERVAL = 5_000;

/**
 * Memória e CPU do daemon e dos serviços. Só pede com `enabled` (quem mostra o consumo está montado)
 * e para com a aba do navegador em segundo plano; o daemon mede no pedido.
 */
export function useResourceUsage(enabled: boolean) {
  return useQuery({
    queryKey: ["resource-usage"],
    queryFn: () => api.resourceUsage(),
    enabled,
    refetchInterval: enabled ? USAGE_INTERVAL : false,
    refetchIntervalInBackground: false,
    staleTime: USAGE_INTERVAL / 2,
    retry: false,
  });
}

/** Memória e CPU em texto (`["1,2 GB", "CPU 35%"]`); sem CPU medida, só a memória. */
export function usageParts(t: TFunction, usage: ProcessUsage | undefined): string[] {
  if (!usage || usage.rss_bytes == null) return [];
  const parts = [bytes(usage.rss_bytes)];
  if (usage.cpu_percent != null) parts.push(t("services.cpu", { value: percent(usage.cpu_percent) }));
  return parts;
}

/** Tem processo no daemon (o que o daemon embutido leva junto ao fechar). */
export const hasProcess = (status: ServiceStatus) =>
  status === "preparing" || status === "starting" || status === "running" || status === "ready" || status === "stopping";

/** Rodando de fato: `ready` é `running` com a saúde respondendo. */
export const isUp = (status: ServiceStatus) => status === "running" || status === "ready";

/**
 * O que cada botão permite em cada estado; nos intermediários só sobra o que faz sentido. Preparando
 * é processo vivo: dá para parar e reiniciar. Rodar só a preparação pede um serviço parado.
 */
export function serviceControls(status: ServiceStatus) {
  const idle = status === "stopped" || status === "exited";
  return {
    start: idle,
    stop: status === "preparing" || status === "starting" || isUp(status),
    restart: status === "preparing" || isUp(status) || status === "exited",
    prepare: idle,
  };
}

/** Cor do ponto de cada estado (tokens do tema), na janela Serviços e no mural ao vivo. */
export const SERVICE_DOT: Record<ServiceStatus, string> = {
  stopped: "bg-queued",
  preparing: "bg-preparing motion-safe:animate-pulse",
  starting: "bg-cancelled motion-safe:animate-pulse",
  running: "bg-running",
  ready: "bg-completed",
  stopping: "bg-cancelled motion-safe:animate-pulse",
  exited: "bg-failed",
};

/** Onde a janela Serviços guarda o serviço escolhido. */
export const SELECTED_SERVICE_KEY = "av.services.selected";
const SELECT_EVENT = "av:service-select";

/** Escolhe o serviço na janela Serviços a partir de outra tela (o mural), esteja ela aberta ou não. */
export function selectService(id: string) {
  try {
    // Fechada, a janela lê a escolha daqui ao abrir.
    localStorage.setItem(SELECTED_SERVICE_KEY, JSON.stringify(id));
  } catch {
    // Armazenamento indisponível: vale só o aviso para a janela aberta.
  }
  window.dispatchEvent(new CustomEvent<string>(SELECT_EVENT, { detail: id }));
}

/** A janela Serviços aberta segue as escolhas feitas por `selectService`. */
export function onServiceSelected(listener: (id: string) => void) {
  const handle = (event: Event) => listener((event as CustomEvent<string>).detail);
  window.addEventListener(SELECT_EVENT, handle);
  return () => window.removeEventListener(SELECT_EVENT, handle);
}

/** Endereço que a porta anunciada abre no navegador do sistema. */
export const portUrl = (port: number) => `http://localhost:${port}`;

/** Sugestões dos perfis de linguagem para um projeto (o daemon lê os arquivos de build). */
export function useServiceSuggestions(projectId: string | null) {
  return useQuery({
    // Fora de SERVICES_KEY: os avisos de estado do WebSocket não releem os arquivos do projeto.
    queryKey: suggestionsKey(projectId),
    queryFn: () => api.serviceSuggestions(projectId!),
    enabled: !!projectId,
    staleTime: 30_000,
    retry: false,
  });
}

/** Perfis de linguagem (padrões de stack trace); não mudam enquanto o daemon roda. */
export function useServiceProfiles() {
  return useQuery({ queryKey: ["service-profiles"], queryFn: () => api.serviceProfiles(), staleTime: Infinity, retry: false });
}

/** Uma execução diferente (start ou restart) pede um WebSocket novo: o log recomeça vazio. */
export const runKey = (service: Pick<Service, "id" | "started_at">) => `${service.id}:${service.started_at ?? ""}`;

function put(qc: QueryClient, service: Service) {
  qc.setQueryData<Service[]>(SERVICES_KEY, (list) =>
    list?.some((s) => s.id === service.id)
      ? list.map((s) => (s.id === service.id ? service : s))
      : list && [...list, service]);
}

function useServiceMutation<V>(fn: (vars: V) => Promise<Service>, options?: {
  mutationKey?: readonly unknown[];
  changesRegistration?: boolean;
}) {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: options?.mutationKey,
    mutationFn: fn,
    onSuccess: (service) => {
      put(qc, service);
      if (options?.changesRegistration) void invalidateServiceSuggestions(qc, service.project_id);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: SERVICES_KEY }),
  });
}

export const useCreateService = () =>
  useServiceMutation(
    ({ projectId, input }: { projectId: string; input: ServiceInput }) => api.createService(projectId, input),
    { changesRegistration: true },
  );

export const useUpdateService = () =>
  useServiceMutation(
    ({ id, input }: { id: string; input: ServiceInput }) => api.updateService(id, input),
    { changesRegistration: true },
  );

export function useDeleteService() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id }: Pick<Service, "id" | "project_id">) => api.deleteService(id),
    onSuccess: (_, { id, project_id }) => {
      qc.setQueryData<Service[]>(SERVICES_KEY, (list) => list?.filter((s) => s.id !== id));
      void invalidateServiceSuggestions(qc, project_id);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: SERVICES_KEY }),
  });
}

export type ServiceAction = "start" | "stop" | "restart" | "prepare";

export function canRunService(service: Service, action: ServiceAction, busy: boolean) {
  return !busy && (action !== "prepare" || !!service.prepare) && serviceControls(service.status)[action];
}

const RUN: Record<ServiceAction, (id: string) => Promise<Service>> = {
  start: (id) => api.startService(id),
  stop: (id) => api.stopService(id),
  restart: (id) => api.restartService(id),
  prepare: (id) => api.prepareService(id),
};

const ACTION_KEY = ["service-action"] as const;

export const useServiceAction = () =>
  useServiceMutation(({ id, action }: { id: string; action: ServiceAction }) => RUN[action](id), { mutationKey: ACTION_KEY });

/**
 * Os serviços do projeto como rodam para uma tarefa isolada, na worktree dela (ADR 0037). A chave começa por
 * `SERVICES_KEY`, então o aviso `services_changed` também relê esta lista.
 */
const taskServicesKey = (taskId: string) => [...SERVICES_KEY, "task", taskId] as const;

export function useTaskServices(taskId: string | undefined, enabled: boolean) {
  return useQuery({
    queryKey: taskServicesKey(taskId ?? ""),
    queryFn: () => api.taskServices(taskId!),
    enabled: enabled && !!taskId,
    staleTime: 5_000,
    retry: false,
  });
}

const TASK_ACTION_KEY = ["task-service-action"] as const;

/** Sobe, para ou reinicia o serviço para a tarefa. Rodar só a preparação não existe na worktree. */
export function useTaskServiceAction(taskId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: [...TASK_ACTION_KEY, taskId],
    mutationFn: ({ id, action }: { id: string; action: Exclude<ServiceAction, "prepare"> }) => api.runTaskService(taskId, id, action),
    onSuccess: (service) =>
      qc.setQueryData<TaskService[]>(taskServicesKey(taskId), (list) => list?.map((s) => (s.id === service.id ? service : s))),
    onSettled: () => qc.invalidateQueries({ queryKey: taskServicesKey(taskId) }),
  });
}

/** Pedidos em andamento por serviço na worktree da tarefa. */
export function usePendingTaskServiceActions(taskId: string): Record<string, ServiceAction> {
  const pending = useMutationState({
    filters: { mutationKey: [...TASK_ACTION_KEY, taskId], status: "pending" },
    select: (m) => m.state.variables as { id: string; action: ServiceAction } | undefined,
  });
  return Object.fromEntries(pending.flatMap((v) => (v ? [[v.id, v.action]] : [])));
}

/** Pedidos em andamento por serviço (de qualquer componente): o stop pode levar segundos. */
export function usePendingServiceActions(): Record<string, ServiceAction> {
  const pending = useMutationState({
    filters: { mutationKey: ACTION_KEY, status: "pending" },
    select: (m) => m.state.variables as { id: string; action: ServiceAction } | undefined,
  });
  return Object.fromEntries(pending.flatMap((v) => (v ? [[v.id, v.action]] : [])));
}
