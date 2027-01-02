// As preferências compartilhadas e a foto de fundo, guardadas pelo daemon (ADR 0127). Aqui fica só a conversa com ele; a ordem
// entre o que está pendente, o que ele tem e a cópia local é de `settings-sync.ts`.
import { ApiError, api, type AppSettings, type AppWallpaper, type AppWallpaperSaved } from "@/api";

/**
 * - `offline`: o daemon não atendeu (parado, abrindo, ou de uma versão sem a rota). Não é erro: o app segue com a cópia local.
 * - `invalid`: o valor foi recusado e seria de novo.
 * - `io`: o daemon atendeu e não conseguiu ler ou gravar.
 */
export type SettingsErrorCode = "offline" | "invalid" | "io";

export class SettingsError extends Error {
  readonly code: SettingsErrorCode;
  constructor(code: SettingsErrorCode, message: string) {
    super(message);
    this.name = "SettingsError";
    this.code = code;
  }
}

export interface SettingsAccess {
  read(): Promise<AppSettings>;
  /** Grava só os campos mudados. */
  merge(set: Record<string, unknown>): Promise<AppSettings>;
  /** Grava só os campos que o daemon ainda não tem. */
  fill(set: Record<string, unknown>): Promise<AppSettings>;
  wallpaperRead(): Promise<AppWallpaper>;
  wallpaperReplace(data: string, onlyIfUnset?: boolean): Promise<AppWallpaperSaved>;
  wallpaperRemove(): Promise<AppWallpaperSaved>;
}

export const isObject = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

const REFUSED = new Set([400, 413, 422]);

function settingsError(error: unknown): SettingsError {
  const message = error instanceof Error ? error.message : String(error);
  if (!(error instanceof ApiError)) return new SettingsError("offline", message);
  if (REFUSED.has(error.status)) return new SettingsError("invalid", message);
  // O erro do daemon traz `code`. Sem ele, quem respondeu foi o proxy do Vite, que dá 500 quando não acha o daemon.
  return new SettingsError(error.status >= 500 && error.code ? "io" : "offline", message);
}

async function call<T>(request: Promise<T>): Promise<T> {
  try {
    return await request;
  } catch (error) {
    throw settingsError(error);
  }
}

export const settingsAccess = (): SettingsAccess => ({
  read: () => call(api.appSettings()),
  merge: (set) => call(api.saveAppSettings(set)),
  fill: (set) => call(api.saveAppSettings(set, true)),
  wallpaperRead: () => call(api.appWallpaper()),
  wallpaperReplace: (data, onlyIfUnset) => call(api.saveAppWallpaper(data, onlyIfUnset)),
  wallpaperRemove: () => call(api.removeAppWallpaper()),
});

const listeners = new Set<() => void>();

/** O daemon avisou que algo mudou, ou a conexão com ele voltou (`lib/daemon/realtime.ts`). */
export function appSettingsChanged() {
  for (const listener of listeners) listener();
}

export function onAppSettingsChanged(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
