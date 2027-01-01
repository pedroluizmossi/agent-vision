import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import i18next from "i18next";
import { api, type Job } from "@/api";
import { BENCHMARKS_KEY } from "@/lib/benchmarks";
import { notifyJobFinished } from "@/lib/notify";
import { pullDetail } from "@/lib/project-clone";

// Jobs (decisão 0017): operações longas que o daemon roda em segundo plano. O cache do Query é a única
// fonte: o WebSocket (`job_changed`) e a leitura de `/api/jobs` só o atualizam, e o aviso de fim sai da
// mudança no cache, esteja aberta ou não a tela que pediu.

export const JOBS_KEY = ["jobs"] as const;

/** O que a varredura de sessões muda. */
export const SESSION_DATA_KEYS = ["usage", "usage-history", "hour-activity", "tool-usage", "session-stats", "session-stat", "local-sessions", "active-sessions", "comms"];

export const isRunning = (job: Pick<Job, "status">) => job.status === "running";

/** O que cada `kind` muda ao terminar. Um `kind` que o app não conhece não relê nada. */
const AFTER: Record<string, (qc: QueryClient) => void> = {
  "projects.clone": (qc) => void qc.invalidateQueries({ queryKey: ["projects"] }),
  "projects.fetch": (qc) => void qc.invalidateQueries({ queryKey: ["projects"] }),
  "av.install": (qc) => void qc.invalidateQueries({ queryKey: ["cli-links"] }),
  "benchmarks.refresh": (qc) => void qc.invalidateQueries({ queryKey: BENCHMARKS_KEY }),
  "sessions.scan": (qc) => {
    for (const key of SESSION_DATA_KEYS) void qc.invalidateQueries({ queryKey: [key] });
  },
  "usage.recalculate": (qc) => void qc.invalidateQueries(),
};

const byNewest = (a: Job, b: Job) => b.started_at.localeCompare(a.started_at) || b.id.localeCompare(a.id);

/** Troca ou insere o job na lista. */
export function upsertJob(qc: QueryClient, job: Job) {
  qc.setQueryData<Job[]>(JOBS_KEY, (list) => {
    if (!list) return [job];
    // A resposta da rota que iniciou pode chegar depois do fim pelo WebSocket.
    if (isRunning(job) && list.some((item) => item.id === job.id && !isRunning(item))) return list;
    const rest = list.filter((item) => item.id !== job.id);
    return [...rest, job].sort(byNewest);
  });
}

export function useJobs() {
  return useQuery({
    queryKey: JOBS_KEY,
    queryFn: () => api.jobs(),
    // O WebSocket traz cada mudança; reler devagar com algo rodando cobre mensagem perdida.
    refetchInterval: (query) => (query.state.data?.some(isRunning) ? 5_000 : false),
  });
}

/** O job mais novo de um `kind` e `target`, rodando ou já terminado. */
export function useLatestJob(kind: string, target: string): Job | undefined {
  const { data } = useJobs();
  return data?.find((job) => job.kind === kind && job.target === target);
}

/** Rótulo do tipo do job; um `kind` sem tradução aparece como veio. */
export const jobLabel = (job: Pick<Job, "kind">) => i18next.t(`jobs.kind.${job.kind}`, { defaultValue: job.kind });

/** Jobs que este app iniciou: os que já voltam terminados da rota ainda releem o que mudam. */
const startedHere = new Set<string>();

/** Põe no cache o job que a rota do assunto devolveu (o novo ou o que já rodava). */
export function trackStartedJob(qc: QueryClient, job: Job) {
  startedHere.add(job.id);
  upsertJob(qc, job);
}

export function useStartJob<Args>(start: (args: Args) => Promise<Job>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: start, onSuccess: (job) => trackStartedJob(qc, job) });
}

export function useCancelJob() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: (id: string) => api.cancelJob(id), onSuccess: (job) => upsertJob(qc, job) });
}

/**
 * Espera o job `id` terminar no cache. Falha e cancelamento rejeitam, com o motivo do daemon, e também o job que o
 * daemon não conhece mais: ele guarda os jobs em memória, e uma reinicialização os perde.
 */
export function waitForJob(qc: QueryClient, id: string): Promise<Job> {
  return new Promise((resolve, reject) => {
    let seen = false;
    let asking = false;
    const find = () => qc.getQueryData<Job[]>(JOBS_KEY)?.find((item) => item.id === id);
    // Uma leitura pedida antes de o job começar também volta sem ele: só a lista de agora diz que ele sumiu.
    const confirmLost = async () => {
      asking = true;
      try {
        const job = (await api.jobs()).find((item) => item.id === id);
        if (job) upsertJob(qc, job);
        else if (!find()) {
          unsubscribe();
          reject(new Error(i18next.t("jobs.lost")));
        }
      } catch {
        // Daemon fora do ar: a próxima leitura da lista confere de novo.
      } finally {
        asking = false;
      }
    };
    const check = () => {
      const job = find();
      if (!job && seen && !asking) void confirmLost();
      if (job) seen = true;
      if (!job || isRunning(job)) return false;
      unsubscribe();
      if (job.status === "done") resolve(job);
      else reject(new Error(job.error ?? i18next.t("jobs.cancelled")));
      return true;
    };
    const unsubscribe = qc.getQueryCache().subscribe((event) => {
      if (event.query.queryKey[0] === JOBS_KEY[0]) check();
    });
    check();
  });
}

/**
 * Transições vistas no cache: o job que estava rodando e terminou relê o que ele muda e avisa. Um job
 * que aparece já terminado só relê, e só se este app o iniciou ou ele terminou depois de o app abrir
 * (não a cada recarga).
 */
export function useJobTransitions() {
  const qc = useQueryClient();
  useEffect(() => {
    const openedAt = Date.now();
    let seen = new Map<string, Job["status"]>();
    const update = () => {
      const list = qc.getQueryData<Job[]>(JOBS_KEY);
      if (!list) return;
      const previous = seen;
      seen = new Map(list.map((job) => [job.id, job.status]));
      for (const job of list) {
        const before = previous.get(job.id);
        if (isRunning(job) || (before !== undefined && before !== "running")) continue;
        if (before === undefined && !startedHere.has(job.id) && Date.parse(job.finished_at ?? job.started_at) < openedAt) continue;
        AFTER[job.kind]?.(qc);
        if (before === "running") notifyJobFinished(job, jobLabel(job), pullDetail(job));
      }
    };
    update();
    return qc.getQueryCache().subscribe((event) => {
      if (event.type === "updated" && event.query.queryKey[0] === JOBS_KEY[0]) update();
    });
  }, [qc]);
}
