// A atualização do agent-vision (ADR 0062). O daemon diz se há versão nova; quem baixa e instala é o shell do desktop
// (`app/src-tauri/src/update.rs`). O andamento é deste processo do app, e não do daemon: por isso mora aqui, e não no cache.
import { useSyncExternalStore } from "react";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { api, type Task } from "@/api";
import { hasProcess } from "@/lib/services";
import { daemonEmbedded, tauri } from "@/lib/tauri";

const CHECK_INTERVAL = 6 * 3_600_000;
const SKIPPED = "av.update.skipped";
const PROGRESS = "av://update-progress";

/** O que o shell responde em `update_support`. */
export interface UpdateSupport {
  version: string;
  /** O pacote com que o app foi instalado; nulo quando ele não sabe se trocar. */
  package: string | null;
  asks_password: boolean;
}

export type UpdatePhase = "idle" | "downloading" | "ready" | "waiting" | "installing";

export interface UpdateState {
  phase: UpdatePhase;
  /** A versão baixada. */
  version: string | null;
  downloaded: number;
  total: number | null;
  error: string | null;
  open: boolean;
}

const IDLE: UpdateState = { phase: "idle", version: null, downloaded: 0, total: null, error: null, open: false };
let state = IDLE;
const listeners = new Set<() => void>();

function patch(change: Partial<UpdateState>) {
  state = { ...state, ...change };
  listeners.forEach((listener) => listener());
}

export const updater = {
  get: () => state,
  subscribe: (listener: () => void) => {
    listeners.add(listener);
    return () => void listeners.delete(listener);
  },
  setOpen: (open: boolean) => patch({ open }),
  /** Instala sozinho quando nenhuma tarefa estiver rodando; `false` desiste. */
  wait: (waiting: boolean) => {
    if (state.phase === "ready" || state.phase === "waiting") patch({ phase: waiting ? "waiting" : "ready" });
  },
  async download() {
    const desktop = tauri();
    if (!desktop || state.phase !== "idle") return;
    patch({ phase: "downloading", downloaded: 0, total: null, error: null });
    const stop = await desktop.event?.listen<{ downloaded: number; total: number | null }>(PROGRESS, ({ payload }) => patch(payload));
    try {
      const version = await desktop.core.invoke<string | null>("update_download");
      patch(version ? { phase: "ready", version } : IDLE);
    } catch (e) {
      patch({ phase: "idle", error: message(e) });
    } finally {
      stop?.();
    }
  },
  /** Com sucesso o app reabre, e nada mais roda aqui. */
  async install() {
    if (state.phase !== "ready" && state.phase !== "waiting") return;
    patch({ phase: "installing", error: null });
    try {
      await tauri()?.core.invoke("update_install");
    } catch (e) {
      patch({ phase: "ready", error: message(e), open: true });
    }
  },
  reset: () => patch(IDLE),
};

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export const useUpdater = () => useSyncExternalStore(updater.subscribe, updater.get);

/** `a` é mais nova que `b`. Só `X.Y.Z`; o que não for isso não conta como novo. */
export function isNewer(a: string | null | undefined, b: string | null | undefined): boolean {
  const parse = (v: string | null | undefined) => /^(\d+)\.(\d+)\.(\d+)$/.exec(v ?? "")?.slice(1).map(Number);
  const [x, y] = [parse(a), parse(b)];
  if (!x || !y) return false;
  const at = x.findIndex((n, i) => n !== y[i]);
  return at >= 0 && x[at]! > y[at]!;
}

export const updateQuery = queryOptions({ queryKey: ["update"], queryFn: () => api.update(), retry: false, staleTime: CHECK_INTERVAL });

const supportQuery = queryOptions({
  queryKey: ["update-support"],
  // Fora do desktop, ou num shell antigo: ninguém troca o app por aqui.
  queryFn: async () => (await tauri()?.core.invoke<UpdateSupport | undefined>("update_support").catch(() => null)) ?? null,
  staleTime: Infinity,
});

const embeddedQuery = queryOptions({ queryKey: ["daemon-embedded"], queryFn: daemonEmbedded, staleTime: Infinity, gcTime: Infinity });

/** O que há para atualizar, juntando o daemon e o app. `enabled` falso: não pergunta. */
export function useUpdate(enabled: boolean) {
  const status = useQuery({ ...updateQuery, enabled, refetchInterval: CHECK_INTERVAL });
  const support = useQuery({ ...supportQuery, enabled }).data ?? null;
  const embedded = useQuery({ ...embeddedQuery, enabled }).data ?? false;
  const latest = status.data?.latest ?? null;
  return {
    status,
    support,
    embedded,
    latest,
    /** O app desktop está atrás da última versão. */
    app: isNewer(latest, support?.version),
    /** O daemon separado está atrás; o embutido vai com o app. */
    daemon: !embedded && (status.data?.available ?? false),
  };
}

export function skippedVersion(): string | null {
  try {
    return localStorage.getItem(SKIPPED);
  } catch {
    return null;
  }
}

export function skipVersion(version: string) {
  try {
    localStorage.setItem(SKIPPED, version);
  } catch {
    // Sem armazenamento, o aviso volta na próxima abertura.
  }
  patch({ open: false });
}

const scheduled = (task: Task) => task.waiting === "schedule";

/** O que para se o app reabrir agora: só importa com o daemon embutido. As agendadas voltam sozinhas. */
export async function interrupted(): Promise<{ tasks: number; services: number }> {
  const [running, queued, services] = await Promise.all([
    api.tasks(200, undefined, { status: "running", chat: "all" }),
    api.tasks(200, undefined, { status: "queued", chat: "all" }),
    api.services(),
  ]);
  return {
    tasks: running.length + queued.filter((task) => !scheduled(task)).length,
    services: services.filter((s) => hasProcess(s.status)).length,
  };
}
