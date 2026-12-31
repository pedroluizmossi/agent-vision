import { useQuery } from "@tanstack/react-query";

// A API global do Tauri (`withGlobalTauri`), presente só no app desktop.
interface TauriGlobal {
  core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> };
  event?: {
    listen<T>(event: string, handler: (event: { payload: T }) => void): Promise<() => void>;
  };
}

export function tauri(): TauriGlobal | undefined {
  return (window as Window & { __TAURI__?: TauriGlobal }).__TAURI__;
}

/** Pedido de fechar a janela, emitido pelo shell (`main.rs`). */
export const CLOSE_REQUESTED = "av://close-requested";

export interface CloseRequest {
  /** O daemon roda dentro do app e termina com ele. */
  embedded: boolean;
  /** Veio do "Sair" da bandeja: fecha mesmo, em vez de voltar para ela. */
  quit?: boolean;
}

/**
 * O daemon é o que o app desktop subiu (embutido, no Linux e no Windows) e termina junto com ele,
 * levando as tarefas em andamento. Fora do desktop (navegador) é sempre `false`: a UI fala com um
 * daemon de fora. A resposta vem do shell (comando `daemon_embedded`) e não muda enquanto o app vive.
 */
export async function daemonEmbedded(): Promise<boolean> {
  const desktop = tauri();
  if (!desktop) return false;
  try {
    return (await desktop.core.invoke<boolean>("daemon_embedded")) === true;
  } catch {
    // Shell antigo, sem o comando: sem certeza, não avisa.
    return false;
  }
}

/** Hook de [`daemonEmbedded`], consultado uma vez por sessão do app. */
export function useDaemonEmbedded(): boolean {
  return useQuery({ queryKey: ["daemon-embedded"], queryFn: daemonEmbedded, staleTime: Infinity, gcTime: Infinity }).data ?? false;
}

export type MemoryBucketKind = "main" | "renderer" | "gpu" | "helper";

export interface MemoryBucket {
  kind: MemoryBucketKind;
  processes: number;
  pssBytes: number;
  rssBytes: number;
  anonBytes: number | null;
  fileBytes: number | null;
}

export interface AppMemoryBreakdown {
  hasPss: boolean;
  embeddedDaemon: boolean;
  totalPssBytes: number;
  totalRssBytes: number;
  processes: number;
  buckets: MemoryBucket[];
}

/** Detalhamento de memória da árvore de processos do app desktop (sob demanda). */
export async function appMemoryBreakdown(): Promise<AppMemoryBreakdown | null> {
  const desktop = tauri();
  if (!desktop) return null;
  try {
    return await desktop.core.invoke<AppMemoryBreakdown>("app_memory_breakdown");
  } catch {
    return null;
  }
}

/** Abre a pasta dos logs no gerenciador de arquivos. Não passa pelo daemon. */
export async function openLogs(): Promise<void> {
  await tauri()?.core.invoke("open_logs");
}

export type CefRendererMode = "auto" | "vulkan" | "max" | "default";
export type EffectiveCefRenderer = "vulkan" | "gl" | "max" | "maxgl" | "default";

export interface CefRendererStatus {
  supported: boolean;
  saved: CefRendererMode;
  active: EffectiveCefRenderer;
  envOverride: CefRendererMode | null;
  wayland: boolean;
  /** Driver da NVIDIA carregado: `auto` e `max` usam OpenGL, porque o Vulkan derruba o processo de GPU. */
  nvidia: boolean;
}

export function effectiveCefRenderer(
  mode: CefRendererMode,
  { wayland, nvidia }: Pick<CefRendererStatus, "wayland" | "nvidia">,
): EffectiveCefRenderer {
  if (mode === "vulkan") return "vulkan";
  if (mode === "max") return nvidia ? "maxgl" : "max";
  if (mode === "default") return "default";
  if (!wayland) return "default";
  return nvidia ? "gl" : "vulkan";
}

/** Estado da renderização do CEF no app desktop (só suportado no Linux). */
export async function cefRendererStatus(): Promise<CefRendererStatus | null> {
  const desktop = tauri();
  if (!desktop) return null;
  try {
    return await desktop.core.invoke<CefRendererStatus>("cef_renderer_status");
  } catch {
    return null;
  }
}

export async function setCefRenderer(mode: CefRendererMode): Promise<CefRendererStatus> {
  const desktop = tauri();
  if (!desktop) throw new Error("Disponível apenas no app desktop.");
  return desktop.core.invoke<CefRendererStatus>("set_cef_renderer", { mode });
}
