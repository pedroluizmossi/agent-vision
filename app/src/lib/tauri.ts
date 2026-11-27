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
