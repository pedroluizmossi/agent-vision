// O processo do daemon visto da janela (ADR 0112): abrir de novo, encerrar e trocar pela versão do app. Só vale para o que o app abriu: de
// um daemon de fora (`av daemon`) cuida quem o subiu, e o embutido termina com a janela.
import { useSyncExternalStore } from "react";
import { queryOptions, useQuery } from "@tanstack/react-query";
import i18next from "i18next";
import { api, type Task } from "@/api";
import { hasProcess } from "@/lib/services";
import { embeddedQuery, tauri } from "@/lib/tauri";

/** Quanto o daemon tem para parar os serviços e as tarefas. */
const STOP_LIMIT_MS = 60_000;
const STOP_POLL_MS = 200;
/** O que cai sempre não é reaberto para sempre. */
const MAX_REOPENS = 3;
const REOPENS_WINDOW_MS = 10 * 60_000;
/** Depois de o daemon abrir, quanto a conexão tem para voltar. */
const RECONNECT_MS = 5000;

/** A versão e quem abriu o daemon. O WebSocket que reconecta relê: ele pode ter voltado em outra. Sem token, vem só a versão. */
export const daemonQuery = queryOptions({
  queryKey: ["daemon-version"],
  queryFn: async () => {
    const { version, started_by } = await api.health();
    return { version, byApp: started_by === "app" };
  },
  retry: false,
  staleTime: Infinity,
});

/** O daemon é o processo próprio do app: só esse a UI encerra, reabre e troca. */
export function useOwnDaemon(): boolean {
  const byApp = useQuery(daemonQuery).data?.byApp;
  const embedded = useQuery(embeddedQuery).data;
  return tauri() !== undefined && byApp === true && embedded === false;
}

const scheduled = (task: Task) => task.waiting === "schedule";

/** O que para se o daemon parar agora. As tarefas agendadas voltam sozinhas. */
export async function interrupted(): Promise<{ tasks: number; services: number; terminals: number }> {
  const [running, queued, services, terminals] = await Promise.all([
    api.tasks(200, undefined, { status: "running", chat: "all" }),
    api.tasks(200, undefined, { status: "queued", chat: "all" }),
    api.services(),
    api.terminals(),
  ]);
  return {
    tasks: running.length + queued.filter((task) => !scheduled(task)).length,
    services: services.filter((s) => hasProcess(s.status)).length,
    terminals: terminals.filter((terminal) => terminal.exit_code === null).length,
  };
}

/** Encerra o daemon e espera ele sair. O que roda nele para. */
export async function stopDaemon(): Promise<void> {
  await api.shutdown();
  const limit = Date.now() + STOP_LIMIT_MS;
  // Enquanto para os serviços e as tarefas, ele ainda responde.
  while (await api.health().then(() => true, () => false)) {
    if (Date.now() > limit) throw new Error(i18next.t("daemon.stuck"));
    await new Promise((resolve) => setTimeout(resolve, STOP_POLL_MS));
  }
}

export interface DaemonProcess {
  phase: "idle" | "opening" | "swapping";
  /** O daemon saiu porque alguém pediu, e não por uma queda: ninguém o abre de novo sem um clique. */
  asked: boolean;
  error: string | null;
}

const IDLE: DaemonProcess = { phase: "idle", asked: false, error: null };
let state = IDLE;
let reopens: number[] = [];
/** A troca automática só é tentada uma vez por abertura do app: se não adiantou, não adianta repetir. */
let swapped = false;
let settling: ReturnType<typeof setTimeout> | undefined;
const listeners = new Set<() => void>();
const opened = new Set<() => void>();

function patch(change: Partial<DaemonProcess>) {
  state = { ...state, ...change };
  listeners.forEach((listener) => listener());
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

async function run(phase: DaemonProcess["phase"], before?: () => Promise<void>) {
  if (state.phase !== "idle") return;
  patch({ phase, error: null });
  try {
    await before?.();
    await tauri()?.core.invoke("daemon_start");
    // A fase só acaba com a conexão de volta ([`daemonProcess.connected`]): antes disso, a tela diria que ele está fora do ar.
    settling = setTimeout(() => patch({ phase: "idle" }), RECONNECT_MS);
    opened.forEach((listener) => listener());
  } catch (e) {
    patch({ phase: "idle", error: message(e) });
  }
}

export const daemonProcess = {
  get: () => state,
  subscribe: (listener: () => void) => {
    listeners.add(listener);
    return () => void listeners.delete(listener);
  },
  /** Avisa quando um daemon novo já responde, para a conexão não esperar a próxima tentativa. */
  onOpened: (listener: () => void) => {
    opened.add(listener);
    return () => void opened.delete(listener);
  },
  connected: () => {
    clearTimeout(settling);
    patch(IDLE);
  },
  lost: (asked: boolean) => patch({ asked }),
  open: () => run("opening"),
  /** Encerra o daemon e abre o da versão do app. O que roda nele para. */
  swap: () => run("swapping", stopDaemon),
  /** Abre de novo o que caiu, sem ninguém pedir. */
  reopen: () => {
    const now = Date.now();
    reopens = reopens.filter((at) => now - at < REOPENS_WINDOW_MS);
    if (reopens.length >= MAX_REOPENS) return;
    reopens.push(now);
    void daemonProcess.open();
  },
  /** Troca de versão sem ninguém pedir, com nada rodando. */
  swapOnce: () => {
    if (swapped) return;
    swapped = true;
    void daemonProcess.swap();
  },
  reset: () => {
    clearTimeout(settling);
    reopens = [];
    swapped = false;
    patch(IDLE);
  },
};

export const useDaemonProcess = () => useSyncExternalStore(daemonProcess.subscribe, daemonProcess.get);
