// A atualização do agent-vision (ADR 0062). O daemon diz se há versão nova; quem baixa e instala é o shell do desktop
// (`app/src-tauri/src/update.rs`). O andamento é deste processo do app, e não do daemon: por isso mora aqui, e não no cache.
import { useSyncExternalStore } from "react";
import { keepPreviousData, queryOptions, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type Task, type UpdateChannel } from "@/api";
import { hasProcess } from "@/lib/services";
import { daemonEmbedded, tauri } from "@/lib/tauri";
import { APP_VERSION } from "@/lib/version";

const CHECK_INTERVAL = 6 * 3_600_000;
const SKIPPED = "av.update.skipped";
const SEEN = "av.update.seen";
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
    let stop: (() => void) | undefined;
    try {
      stop = await desktop.event?.listen<{ downloaded: number; total: number | null }>(PROGRESS, ({ payload }) => patch(payload));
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

/**
 * `a` é mais nova que `b`. Só `X.Y.Z` e `X.Y.Z-beta.N` (o canal beta, ADR 0078), que vem antes da estável `X.Y.Z`; o que não
 * for isso não conta como novo.
 */
export function isNewer(a: string | null | undefined, b: string | null | undefined): boolean {
  const parse = (v: string | null | undefined) =>
    /^(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?$/.exec(v ?? "")?.slice(1).map((n) => (n === undefined ? Infinity : Number(n)));
  const [x, y] = [parse(a), parse(b)];
  if (!x || !y) return false;
  const at = x.findIndex((n, i) => n !== y[i]);
  return at >= 0 && x[at]! > y[at]!;
}

export const isBeta = (version: string | null | undefined) => version?.includes("-beta.") ?? false;

/** O beta só sai como AppImage: num `.deb` ou `.rpm` o app não tem o que instalar. Sem pacote, é o navegador ou um compilado. */
export const betaFits = (support: UpdateSupport | null) => !support?.package || support.package === "appimage";

export const updateQuery = queryOptions({ queryKey: ["update"], queryFn: () => api.update(), retry: false, staleTime: CHECK_INTERVAL });

const supportQuery = queryOptions({
  queryKey: ["update-support"],
  // Fora do desktop, ou num shell antigo: ninguém troca o app por aqui.
  queryFn: async () => (await tauri()?.core.invoke<UpdateSupport | undefined>("update_support").catch(() => null)) ?? null,
  staleTime: Infinity,
});

export const useUpdateSupport = () => useQuery(supportQuery).data ?? null;

const embeddedQuery = queryOptions({ queryKey: ["daemon-embedded"], queryFn: daemonEmbedded, staleTime: Infinity, gcTime: Infinity });

// Sem token a saúde também traz a versão. O WebSocket que reconecta relê: o daemon pode ter voltado em outra.
const daemonVersionQuery = queryOptions({ queryKey: ["daemon-version"], queryFn: async () => (await api.health()).version, retry: false, staleTime: Infinity });

/** As versões em uso, sem perguntar nada para fora. `behind`: quem ficou para trás quando o app e o daemon diferem. */
export function useVersions() {
  const app = useQuery(supportQuery).data?.version ?? APP_VERSION;
  const daemon = useQuery(daemonVersionQuery).data ?? null;
  const behind = isNewer(app, daemon) ? "daemon" as const : isNewer(daemon, app) ? "app" as const : null;
  return { app, daemon, behind };
}

/** As notas das versões. `latest`, quando já se sabe dela, força uma leitura nova se as notas guardadas não a tiverem. */
export function useReleases(enabled: boolean, latest: string | null) {
  return useQuery({
    queryKey: ["update-releases", latest],
    queryFn: async () => {
      const list = await api.releases();
      const missing = latest !== null && list.enabled && !list.error && !list.releases.some((r) => r.version === latest);
      return missing ? api.releases(true) : list;
    },
    enabled,
    retry: false,
    staleTime: CHECK_INTERVAL,
    placeholderData: keepPreviousData,
  });
}

/** Procura na hora, também com a procura automática desligada, e relê as notas que estiverem na tela. */
export function useUpdateCheck() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async () => {
      const [status] = await Promise.all([api.update(true), api.releases(true).catch(() => null)]);
      return status;
    },
    onSuccess: (status) => {
      client.setQueryData(updateQuery.queryKey, status);
      void client.invalidateQueries({ queryKey: ["update-releases"] });
    },
  });
}

const channelQuery = queryOptions({ queryKey: ["update-channel"], queryFn: () => api.updateChannel(), retry: false });

export const useUpdateChannel = () => useQuery(channelQuery);

/** Troca o canal e esquece o que veio do anterior, também o pacote já baixado. Só pergunta de novo com a procura ligada. */
export function useSaveUpdateChannel() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (channel: UpdateChannel) => api.saveUpdateChannel(channel),
    onSuccess: (info) => {
      client.setQueryData(channelQuery.queryKey, info);
      updater.reset();
      void client.resetQueries({ queryKey: updateQuery.queryKey });
    },
  });
}

/** O que há para atualizar, juntando o daemon e o app. `enabled` falso: não pergunta. */
export function useUpdate(enabled: boolean) {
  const status = useQuery({ ...updateQuery, enabled, refetchInterval: CHECK_INTERVAL });
  const support = useQuery(supportQuery).data ?? null;
  const embedded = useQuery(embeddedQuery).data ?? false;
  const latest = status.data?.latest ?? null;
  return {
    status,
    support,
    embedded,
    latest,
    /** O app desktop está atrás da última versão. */
    app: isNewer(latest, support?.version) && (!isBeta(latest) || betaFits(support)),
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

/** Se esta versão é mais nova que a da última abertura, e guarda a de agora. A primeira abertura não conta. */
export function justUpdated(version: string): boolean {
  try {
    const seen = localStorage.getItem(SEEN);
    if (seen !== version) localStorage.setItem(SEEN, version);
    return isNewer(version, seen);
  } catch {
    return false;
  }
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
