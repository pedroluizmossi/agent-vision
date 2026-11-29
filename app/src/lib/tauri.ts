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
}

/**
 * O daemon é o que o app desktop subiu (embutido no Linux, no WSL no Windows) e termina junto com ele,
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
