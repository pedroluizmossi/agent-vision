// Sincronização das preferências do app (ADR 0127): separa o que é só desta janela do que o daemon guarda para todas, migra a
// cópia antiga uma vez e mantém o daemon e as janelas em dia. Com o daemon parado, vale a cópia local, e o que mudar espera
// na fila de pendentes.
//
// Uma rodada por vez, com a trava das abas na mão: lê, completa o que o daemon não tem, manda os pendentes e só então aplica, uma
// vez, a última resposta. O que muda no meio espera a rodada seguinte.
//
// Não depende do React: recebe o acesso (`SettingsAccess`), o armazenamento local e os retornos de
// mudança/erro. Fica testável com um acesso e um armazenamento falsos.
import {
  DEFAULT_SETTINGS,
  LOCAL_KEYS,
  MASCOTS_FROM,
  SETTINGS_STORAGE_KEY,
  SHARED_KEYS,
  isLocalSettingKey,
  isSharedSettingKey,
  parseUserSettings,
  type LocalSettingKey,
  type SharedSettingKey,
  type UserSettings,
} from "@/lib/user-settings";
import { SettingsError, isObject, type SettingsAccess, type SettingsErrorCode } from "@/lib/app-settings";
import type { AppSettings } from "@/api";
import { readKey, resolveStorage, writeKey, type SettingsStorage } from "@/lib/settings-storage";
import {
  confirmPendingAccess,
  createPending,
  latestByField,
  removePendingRecords,
  scanPendings,
  type PendingRecord,
} from "@/lib/settings-pending";
import {
  SETTINGS_BEFORE_FILE_KEY,
  allSharedFromText,
  migrationFields,
  parseBeforeFile,
  readInitialSettings,
  readPrefsMigrated,
  storePrefsMigrated,
  writeBeforeFile,
  type BeforeFile,
} from "@/lib/settings-migration";

export const SETTINGS_PENDING_LOCK = "av.settings.pending";

export interface SettingsLocks {
  request<T>(name: string, callback: () => Promise<T>): Promise<T>;
}

export interface SettingsSyncFailure {
  code: Exclude<SettingsErrorCode, "offline"> | "storage";
  /** Onde a falha aconteceu: ao ler do daemon ou ao gravar. */
  operation: "read" | "write";
  message: string;
}

export interface SettingsSyncOptions {
  access: SettingsAccess;
  storage?: SettingsStorage | null;
  now?: () => number;
  newId?: () => string;
  locks?: SettingsLocks | null;
  onSettings: (settings: UserSettings) => void;
  /** Chamada uma vez quando a abertura terminou com o daemon lido e o resultado aplicado. */
  onReady?: () => void;
  /** Aviso para a tela; o módulo lembra de avisar uma vez por falha até a operação seguinte dar certo. */
  onError?: (failure: SettingsSyncFailure) => void;
  /** Chamado toda vez que uma versão da foto é conhecida, inclusive quando igual. */
  onWallpaper?: (version: string | null) => void;
  /**
   * Ponto de extensão da migração da foto (`lib/glass-wallpaper.ts`). Devolve `true` quando não há
   * mais foto desta origem para migrar. Sem ele, `done` jamais vira `true`.
   */
  migrateWallpaper?: () => Promise<boolean> | boolean;
}

export interface SettingsSync {
  readonly settings: UserSettings;
  start(): void;
  stop(): void;
  change(patch: Partial<UserSettings>): void;
  check(): Promise<void>;
  /** Algo pode ter mudado: confere agora ou, com uma conferência em curso, logo depois dela. */
  changed(): void;
}

/** Espera antes de tentar de novo quando o daemon atende e falha: dobra a cada vez, até o máximo. */
const RETRY_MS = 2_000;
const MAX_RETRY_MS = 60_000;

function parseObjectText(text: string | null): Record<string, unknown> {
  if (!text) return {};
  try {
    const parsed: unknown = JSON.parse(text);
    return isObject(parsed) ? parsed : {};
  } catch {
    return {};
  }
}

let localLockChain: Promise<unknown> = Promise.resolve();
let idCounter = 0;

function defaultId(): string {
  try {
    if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") return crypto.randomUUID();
  } catch {
    // sem crypto.randomUUID
  }
  idCounter += 1;
  return `${Date.now().toString(36)}-${idCounter.toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

const codeOf = (error: unknown): SettingsErrorCode => (error instanceof SettingsError ? error.code : "io");
const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

export function createSettingsSync(options: SettingsSyncOptions): SettingsSync {
  const storage = resolveStorage(options.storage);
  const now = options.now ?? (() => Date.now());
  const newId = options.newId ?? defaultId;
  const access = options.access;

  let settings = readInitialSettings(storage);
  let started = false;
  let opened = false;
  let running: Promise<void> | null = null;
  let again = false;
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  let retryMs = RETRY_MS;
  let beforeFile: BeforeFile | null = null;
  let prefsMigrated = false;
  let appliedVersion: string | null = null;
  /** O que falta completar no daemon: nada é aplicado nem mandado antes disso dar certo. */
  let dueFill: Record<string, unknown> | null = null;
  let storageFailureReported = false;
  const reported = new Set<SettingsSyncFailure["operation"]>();
  const memoryPendings = new Map<string, PendingRecord>();
  /** Campos locais que não couberam no armazenamento e valem só nesta janela. */
  const memoryLocal = new Map<LocalSettingKey, unknown>();

  /** Espera a resposta e avisa da falha, uma vez até uma rodada dar certo. Daemon parado não é falha: o que mudou espera na fila. */
  async function ask(operation: SettingsSyncFailure["operation"], request: Promise<AppSettings>): Promise<AppSettings> {
    try {
      return await request;
    } catch (error) {
      const code = codeOf(error);
      if (started && code !== "offline" && !reported.has(operation)) {
        reported.add(operation);
        options.onError?.({ code, operation, message: messageOf(error) });
      }
      throw error;
    }
  }

  const reportStorage = () => {
    if (storageFailureReported) return;
    storageFailureReported = true;
    options.onError?.({ code: "storage", operation: "write", message: "não foi possível guardar a cópia local das preferências" });
  };
  const clearStorage = () => { storageFailureReported = false; };

  function readRaw(): Record<string, unknown> {
    return parseObjectText(readKey(storage, SETTINGS_STORAGE_KEY));
  }

  function writeRaw(raw: Record<string, unknown>): boolean {
    const ok = writeKey(storage, SETTINGS_STORAGE_KEY, JSON.stringify(raw));
    if (ok) clearStorage();
    else reportStorage();
    return ok;
  }

  function adopt(raw: Record<string, unknown>) {
    settings = parseUserSettings(raw as Partial<Record<keyof UserSettings, unknown>>);
    options.onSettings(settings);
  }

  /** A cópia do texto de antes da primeira mudança ou resposta, gravada uma vez. */
  function ensureBeforeFile(): BeforeFile {
    if (beforeFile) return beforeFile;
    const text = readKey(storage, SETTINGS_BEFORE_FILE_KEY);
    beforeFile = text === null ? { settings: readKey(storage, SETTINGS_STORAGE_KEY), done: false } : parseBeforeFile(text) ?? { settings: null, done: false };
    if (text === null && !writeBeforeFile(storage, beforeFile)) reportStorage();
    return beforeFile;
  }

  function queuePending(field: SharedSettingKey, value: unknown) {
    const record: PendingRecord = { id: newId(), at: now(), field, value, key: null };
    if (createPending(storage, memoryPendings, record)) clearStorage();
    else reportStorage();
  }

  /** O que esta janela tem para completar o daemon: na migração, o que difere do padrão; num banco refeito, a cópia inteira. */
  function ownFields(): Record<string, unknown> {
    return prefsMigrated
      ? allSharedFromText(storage, readKey(storage, SETTINGS_STORAGE_KEY))
      : migrationFields(storage, ensureBeforeFile().settings);
  }

  function applyResponse(state: AppSettings) {
    const pending = latestByField(scanPendings(storage, memoryPendings));
    const raw = readRaw();
    const requested: Record<string, unknown> = { ...raw };
    for (const key of SHARED_KEYS) {
      const record = pending.get(key);
      if (record) requested[key] = record.value;
      else if (Object.prototype.hasOwnProperty.call(state.settings, key)) requested[key] = state.settings[key];
      else requested[key] = DEFAULT_SETTINGS[key];
    }
    requested.mascotsFrom = MASCOTS_FROM;
    const parsed = parseUserSettings(requested as Partial<Record<keyof UserSettings, unknown>>);

    // Relê antes de gravar: outra aba da mesma origem pode ter mudado um campo local ou desconhecido.
    const latestRaw = readRaw();
    const nextRaw: Record<string, unknown> = { ...latestRaw };
    for (const key of SHARED_KEYS) nextRaw[key] = parsed[key];
    for (const [key, value] of memoryLocal) nextRaw[key] = value;
    nextRaw.mascotsFrom = MASCOTS_FROM;
    if (writeRaw(nextRaw)) memoryLocal.clear();
    // Larguras e painéis abertos são desta janela: o que outra aba gravou no mesmo armazenamento só vale na próxima abertura.
    adopt({ ...nextRaw, ...Object.fromEntries(LOCAL_KEYS.map((key) => [key, settings[key]])) });
    appliedVersion = state.version;
    options.onWallpaper?.(state.wallpaper);
  }

  async function migratePhoto() {
    const before = ensureBeforeFile();
    if (before.done || !prefsMigrated || !options.migrateWallpaper) return;
    if (!(await options.migrateWallpaper())) return;
    beforeFile = { ...before, done: true };
    if (!writeBeforeFile(storage, beforeFile)) reportStorage();
  }

  function withOriginLock<T>(run: () => Promise<T>): Promise<T> {
    const locks = options.locks !== undefined
      ? options.locks
      : (typeof navigator !== "undefined" ? (navigator.locks as SettingsLocks | undefined) ?? null : null);
    if (locks && typeof locks.request === "function") {
      return locks.request(SETTINGS_PENDING_LOCK, () => run());
    }
    const next = localLockChain.then(run, run);
    localLockChain = next.then(() => undefined, () => undefined);
    return next;
  }

  /** Manda um pedido. Recusado, manda um campo por vez: um valor que o daemon nunca aceitaria não prende os outros. */
  async function sendFields(
    fields: Record<string, unknown>,
    send: (set: Record<string, unknown>) => Promise<AppSettings>,
    settled: (names: string[], answer: AppSettings | null) => void = () => undefined,
  ): Promise<AppSettings | null> {
    const names = Object.keys(fields);
    try {
      const answer = await ask("write", send(fields));
      settled(names, answer);
      return answer;
    } catch (error) {
      if (codeOf(error) !== "invalid") throw error;
      if (names.length <= 1) {
        settled(names, null);
        return null;
      }
    }
    let last: AppSettings | null = null;
    for (const name of names) last = await sendFields({ [name]: fields[name] }, send, settled) ?? last;
    return last;
  }

  /** Completa o que falta no daemon, sem passar por cima do que ele já tem. */
  async function payFill(): Promise<AppSettings | null> {
    if (!dueFill) return null;
    const answer = await sendFields(dueFill, access.fill);
    dueFill = null;
    // Tudo recusado: falta saber o que vale.
    return answer ?? ask("read", access.read());
  }

  async function syncLocked() {
    if (!started) return;
    prefsMigrated ||= readPrefsMigrated(storage, ensureBeforeFile());
    confirmPendingAccess(storage, memoryPendings);
    let state: AppSettings | null = null;
    if (!dueFill) {
      state = await ask("read", access.read());
      if (!prefsMigrated || !state.saved) dueFill = ownFields();
    }
    state = await payFill() ?? state;

    const records = scanPendings(storage, memoryPendings);
    const fields = Object.fromEntries([...latestByField(records)].map(([field, record]) => [field, record.value]));
    try {
      if (records.length > 0) {
        await sendFields(fields, access.merge, (names, answer) => {
          // O banco foi refeito depois da leitura: a resposta só tem o que acabou de ir.
          if (answer && !answer.saved) dueFill ??= ownFields();
          removePendingRecords(storage, memoryPendings, records.filter((record) => names.includes(record.field)));
          state = answer ?? state;
        });
        state = await payFill() ?? state;
      }
    } finally {
      // Também quando o envio falha: o que outra janela mudou aparece aqui, e o pendente continua valendo por cima.
      if (started && state && !dueFill) settle(state, records.length > 0);
    }
  }

  function settle(state: AppSettings, sent: boolean) {
    if (!opened || sent || state.version !== appliedVersion) applyResponse(state);
    else options.onWallpaper?.(state.wallpaper);
    if (prefsMigrated || state.version === null) return;
    prefsMigrated = true;
    if (!storePrefsMigrated(storage)) reportStorage();
  }

  async function round() {
    clearTimeout(retryTimer);
    try {
      await withOriginLock(syncLocked);
      reported.clear();
      retryMs = RETRY_MS;
    } catch (error) {
      // Daemon parado: a volta da conexão chama `changed`. Se ele atendeu e falhou, ninguém avisaria.
      if (!started || codeOf(error) === "offline") return;
      retryTimer = setTimeout(triggerCheck, retryMs);
      retryMs = Math.min(retryMs * 2, MAX_RETRY_MS);
      return;
    }
    // A foto que não foi agora tenta na próxima rodada.
    await migratePhoto().catch(() => undefined);
    if (opened || !started) return;
    opened = true;
    options.onReady?.();
  }

  function runCheck(): Promise<void> {
    if (!started) return Promise.resolve();
    running ??= (async () => {
      try {
        do {
          again = false;
          await round();
        } while (again && started);
      } finally {
        running = null;
      }
    })();
    return running;
  }

  /** Mudança, foco, visibilidade e o aviso do daemon pedem uma rodada; com uma em curso, outra depois dela. */
  function triggerCheck() {
    if (running) again = true;
    else void runCheck();
  }

  const onFocus = () => {
    if (!document.hidden) triggerCheck();
  };

  return {
    get settings() { return settings; },
    start() {
      if (started) return;
      started = true;
      ensureBeforeFile();
      window.addEventListener("focus", onFocus);
      document.addEventListener("visibilitychange", onFocus);
      triggerCheck();
    },
    stop() {
      if (!started) return;
      started = false;
      clearTimeout(retryTimer);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onFocus);
    },
    change(patch: Partial<UserSettings>) {
      const local: [LocalSettingKey, unknown][] = [];
      const shared: [SharedSettingKey, unknown][] = [];
      for (const [key, value] of Object.entries(patch)) {
        if (isLocalSettingKey(key)) local.push([key, value]);
        else if (isSharedSettingKey(key)) shared.push([key, value]);
        // `agent`, `defaultModels`, `claudeAccount` (e desconhecidos) nunca vão nas preferências compartilhadas.
      }
      if (local.length === 0 && shared.length === 0) return;

      ensureBeforeFile();
      const next: Record<string, unknown> = { ...settings };
      for (const [key, value] of [...local, ...shared]) next[key] = value;
      settings = next as unknown as UserSettings;
      options.onSettings(settings);

      // Relê a chave para trocar só os campos mudados: várias abas dividem o mesmo `av.settings`.
      const raw = readRaw();
      for (const [key, value] of local) raw[key] = value;
      if (shared.length > 0) {
        const missingMarker = raw.mascotsFrom !== MASCOTS_FROM;
        for (const [key, value] of shared) raw[key] = value;
        raw.mascotsFrom = MASCOTS_FROM;
        // Preserva o comportamento de readCliMascots: quem ainda não tinha a marca precisa
        // gravar o time expandido junto, senão a próxima leitura o perderia.
        if (missingMarker) raw.cliMascots = settings.cliMascots;
      }
      const rawSaved = writeRaw(raw);
      for (const [key, value] of local) {
        if (rawSaved) memoryLocal.delete(key);
        else memoryLocal.set(key, value);
      }

      if (shared.length > 0) {
        for (const [field, value] of shared) queuePending(field, value);
        triggerCheck();
      }
    },
    check() {
      return runCheck();
    },
    changed: triggerCheck,
  };
}
