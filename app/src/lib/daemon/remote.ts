// O cache das outras máquinas e das tarefas delas (ADR 0126). As chaves são próprias, com a máquina, e nenhuma lista local as recebe:
// filas, custos e contagens daqui não contam o que roda lá.
import { useCallback } from "react";
import { queryOptions, useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { ApiError, api, isIdle, type ProjectGrant, type RemoteAction, type RemoteSpec, type RemoteTask, type TaskEvent, type TaskPartial } from "@/api";
import { olderThan, onlyCopy, remoteRunning } from "@/lib/remote-tasks";
import { clearDraft, taskDraftScope } from "@/lib/drafts";
import { forgetWorkspace } from "@/lib/task-workspace";
import { remoteKeys } from "./cache";

/** Um daemon de antes das máquinas não tem estas rotas: é o mesmo que não ter nenhuma. */
const orNone = <T,>(none: T) => (error: unknown): T => {
  if (error instanceof ApiError && error.status === 404) return none;
  throw error;
};

export const machinesQuery = queryOptions({ queryKey: remoteKeys.machines, queryFn: () => api.machines().catch(orNone(null)) });

export const useMachines = () => useQuery(machinesQuery);

/** `null`: a máquina ainda não contou o que libera. */
export function useMachineCatalog(id: string | null, enabled = true) {
  return useQuery({
    queryKey: remoteKeys.catalog(id ?? ""), queryFn: () => api.machineCatalog(id!).catch(orNone(null)), enabled: enabled && !!id,
  });
}

export const useMachineGrants = (enabled: boolean) => useQuery({ queryKey: remoteKeys.grants, queryFn: () => api.machineGrants(), enabled });

export function useInviteMachine() {
  return useMutation({ mutationFn: (addr?: string) => api.inviteMachine(addr), gcTime: 0 });
}

export function useRemoveMachine() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: (id: string) => api.removeMachine(id), onSettled: () => refreshMachines(qc) });
}

/** `null`: retira a liberação. */
export function useSetMachineGrant() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ project, grant }: { project: string; grant: Omit<ProjectGrant, "project_id"> | null }): Promise<unknown> =>
      grant ? api.setMachineGrant(project, grant) : api.removeMachineGrant(project),
    onSettled: () => qc.invalidateQueries({ queryKey: remoteKeys.grants }),
  });
}

/** Fica no cache mesmo sem tela que a mostre: é dela que saem os avisos. */
export const remoteTasksQuery = queryOptions({
  queryKey: remoteKeys.tasks, queryFn: () => api.remoteTasks().catch(orNone<RemoteTask[]>([])), gcTime: Number.POSITIVE_INFINITY,
});

export const useRemoteTasks = () => useQuery(remoteTasksQuery);

/** Uma tarefa só: as mudanças das outras não redesenham quem a mostra. `null`: não está mais aqui. */
export function useRemoteTask(id: string | null | undefined) {
  const select = useCallback((list: RemoteTask[]) => list.find((remote) => remote.id === id) ?? null, [id]);
  return useQuery({ ...remoteTasksQuery, select, enabled: !!id });
}

export const remoteTaskIn = (qc: QueryClient, id: string) => qc.getQueryData<RemoteTask[]>(remoteKeys.tasks)?.find((remote) => remote.id === id);

const remoteEventsQuery = (machine: string, id: string) => queryOptions({
  queryKey: remoteKeys.events(machine, id), queryFn: () => api.remoteEvents(id), structuralSharing: false, gcTime: 30 * 60_000,
});

export const useRemoteEvents = (remote: RemoteTask) => useQuery(remoteEventsQuery(remote.machine_id, remote.id));

/** O diff não fica guardado aqui: vem da máquina, a cada abertura. */
export function useRemoteReview(remote: RemoteTask, enabled: boolean) {
  return useQuery({ queryKey: remoteKeys.review(remote.machine_id, remote.id), queryFn: () => api.remoteReview(remote.id), enabled, staleTime: 0, retry: false });
}

/** A tarefa nova ou mudada na lista. `answer`: veio na resposta de um pedido, que pode ser mais velha que o cache. */
export function upsertRemote(qc: QueryClient, remote: RemoteTask, answer = false) {
  const { fetchStatus } = qc.getQueryState(remoteKeys.tasks) ?? {};
  qc.setQueryData<RemoteTask[]>(remoteKeys.tasks, (list) => {
    const known = list?.find((other) => other.id === remote.id);
    if (!list || (answer && known && olderThan(remote, known))) return list;
    return known ? list.map((other) => (other === known ? remote : other))
      : [remote, ...list].sort((a, b) => b.created_at.localeCompare(a.created_at));
  });
  // A leitura em voo pode ser de antes desta mudança.
  if (fetchStatus === "fetching") void qc.invalidateQueries({ queryKey: remoteKeys.tasks });
}

function dropRemote(qc: QueryClient, id: string, known = remoteTaskIn(qc, id)) {
  const { fetchStatus } = qc.getQueryState(remoteKeys.tasks) ?? {};
  qc.setQueryData<RemoteTask[]>(remoteKeys.tasks, (list) => list?.filter((remote) => remote.id !== id));
  if (known) {
    qc.removeQueries({ queryKey: remoteKeys.events(known.machine_id, id) });
    qc.removeQueries({ queryKey: remoteKeys.review(known.machine_id, id) });
  }
  forgetWorkspace(id);
  clearDraft(taskDraftScope(id));
  // A leitura em voo pode ser de antes, e traria a tarefa de volta.
  if (fetchStatus === "fetching") void qc.invalidateQueries({ queryKey: remoteKeys.tasks });
}

function refreshMachines(qc: QueryClient) {
  for (const queryKey of [remoteKeys.machines, remoteKeys.catalogs, remoteKeys.grants, remoteKeys.tasks]) void qc.invalidateQueries({ queryKey });
}

/**
 * O id de cada pedido que ainda não teve resposta. Se ela se perdeu, mandar o mesmo de novo repete o id, e o daemon não o faz duas
 * vezes. Uma recusa encerra o pedido: o próximo é outro.
 */
const unanswered = new Map<string, string>();

/** Não são recusas: a ligação caiu, o prazo passou ou a máquina parou no meio, com o pedido já lá. */
const UNKNOWN_OUTCOME: ReadonlySet<string | undefined> = new Set(["offline", "machine_timeout", "internal"]);

async function once<T>(body: string, run: (id: string) => Promise<T>): Promise<T> {
  const id = unanswered.get(body) ?? crypto.randomUUID();
  unanswered.set(body, id);
  try {
    const answer = await run(id);
    unanswered.delete(body);
    return answer;
  } catch (error) {
    if (error instanceof ApiError && error.status < 500 && !UNKNOWN_OUTCOME.has(error.code)) unanswered.delete(body);
    throw error;
  }
}

export function useCreateRemoteTask() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { machine_id: string; spec: RemoteSpec }) => once(JSON.stringify(body), (id) => api.createRemoteTask({ id, ...body })),
    onSuccess: (remote) => upsertRemote(qc, remote, true),
  });
}

export function useRemoteAction(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (action: RemoteAction) => once(`${id} ${JSON.stringify(action)}`, (ref) => api.remoteAction(id, { id: ref, action })),
    onSuccess: (remote) => upsertRemote(qc, remote, true),
  });
}

/** Dispensa uma ação recusada, ou retira a que ainda não saiu. */
export function useDropRemoteAction(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (action: string) => api.dropRemoteAction(id, action),
    onSuccess: (remote) => upsertRemote(qc, remote, true),
    // Ela pode ter saído no meio do clique: a lista de agora diz o que ficou.
    onError: () => void qc.invalidateQueries({ queryKey: remoteKeys.tasks }),
  });
}

export function useResolveRemote(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (resend: boolean) => api.resolveRemoteTask(id, resend),
    onSuccess: (remote) => upsertRemote(qc, remote, true),
    // Sem esperar por ela: a tela vai logo para a tarefa que voltou.
    onSettled: () => void qc.invalidateQueries({ queryKey: remoteKeys.tasks }),
  });
}

/**
 * `true`: a tarefa saiu. `false`: o pedido ficou na fila até a máquina confirmar. O daemon responde o mesmo nos dois casos, então quem
 * diz é a lista: até lá a tarefa e o rascunho ficam, e `remote_task_deleted` os tira.
 */
export function useDeleteRemote() {
  const qc = useQueryClient();
  const reread = () => qc.refetchQueries({ queryKey: remoteKeys.tasks, exact: true });
  return useMutation({
    mutationFn: async ({ remote, force }: { remote: RemoteTask; force: boolean }) => {
      await api.deleteRemoteTask(remote.id, force);
      if (!force && !onlyCopy(remoteTaskIn(qc, remote.id) ?? remote)) {
        await reread();
        if (remoteTaskIn(qc, remote.id)) return false;
      }
      dropRemote(qc, remote.id, remote);
      return true;
    },
    onError: () => void reread(),
  });
}

/** Só o que `realtime.ts` precisa do tratador das parciais. */
interface Partials { push(partial: TaskPartial): void; clear(id: string, seq?: number): void }

/** As mensagens do WebSocket sobre as outras máquinas. */
export function remoteSync(qc: QueryClient, partials: Partials, disposed: () => boolean, changed: (before: RemoteTask, now: RemoteTask) => void) {
  /** Até onde cada conversa precisa chegar, com a busca em voo. */
  const wanted = new Map<string, number>();
  const cached = (id: string) => qc.getQueryCache().findAll({ queryKey: ["remote-events"] }).find((query) => query.queryKey[2] === id);
  const eventsOf = (id: string) => cached(id)?.state.data as TaskEvent[] | undefined;
  const lastOf = (id: string) => eventsOf(id)?.at(-1)?.seq ?? 0;

  const append = (id: string, events: readonly TaskEvent[]) => {
    const query = cached(id);
    const last = lastOf(id);
    const fresh = events.filter((event) => event.seq > last);
    if (!query || !fresh.length) return;
    partials.clear(id, fresh.at(-1)!.seq);
    qc.setQueryData<TaskEvent[]>(query.queryKey, (old) => [...(old ?? []), ...fresh]);
  };

  /** Busca do último evento que já está aqui em diante. `through`: até onde se sabe que há. */
  const catchUp = async (id: string, through: number) => {
    const query = cached(id);
    if (!query) return;
    const flying = wanted.has(id);
    wanted.set(id, Math.max(wanted.get(id) ?? 0, through));
    if (flying) return;
    try {
      // A primeira leitura da tela ainda está em voo: o resto vem depois dela.
      if (!query.state.data) await qc.ensureQueryData({ ...remoteEventsQuery(query.queryKey[1] as string, id) });
      while (!disposed() && lastOf(id) < wanted.get(id)!) {
        const before = lastOf(id);
        append(id, await api.remoteEvents(id, before));
        // A cópia daqui ainda não chegou lá: o próximo aviso traz o resto.
        if (lastOf(id) === before) return;
      }
    } catch {
      // Fica o que já se tem; o próximo aviso ou a reconexão tenta de novo.
    } finally {
      wanted.delete(id);
    }
  };

  return {
    machines: () => refreshMachines(qc),
    updated(remote: RemoteTask) {
      const before = remoteTaskIn(qc, remote.id);
      upsertRemote(qc, remote);
      // Sem a ligação, ou com o turno acabado, a resposta pela metade não continua.
      if (!remoteRunning(remote)) partials.clear(remote.id);
      if (before && before.task?.status !== remote.task?.status && remote.task && isIdle(remote.task.status)) {
        void qc.invalidateQueries({ queryKey: remoteKeys.review(remote.machine_id, remote.id) });
      }
      if (remote.last_seq > lastOf(remote.id)) void catchUp(remote.id, remote.last_seq);
      if (before) changed(before, remote);
    },
    events({ id, events }: { id: string; events: TaskEvent[] }) {
      if (!events.length || !cached(id)) return;
      const held = eventsOf(id);
      // Um salto na numeração é um aviso perdido: o que falta vem da cópia.
      if (held && events[0]!.seq <= lastOf(id) + 1) append(id, events);
      else void catchUp(id, events.at(-1)!.seq);
    },
    partial(partial: TaskPartial) {
      if (lastOf(partial.task_id) <= partial.seq) partials.push(partial);
    },
    deleted: (id: string) => dropRemote(qc, id),
    /** Depois de perder mensagens: a lista inteira, e de cada conversa só o que falta. */
    resync() {
      void qc.fetchQuery({ ...remoteTasksQuery, staleTime: 0 }).then((list) => {
        for (const remote of list) void catchUp(remote.id, remote.last_seq);
      }, () => {});
    },
    /** A primeira lista desta conexão, mesmo com a barra lateral fechada. */
    start: () => void qc.prefetchQuery(remoteTasksQuery),
  };
}
