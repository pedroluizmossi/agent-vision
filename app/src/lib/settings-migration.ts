// Migração das preferências antigas (ADR 0127): a cópia de antes da migração, a marca de migração,
// a origem das preferências antigas e os campos que o `fill` manda.
import { isObject } from "@/lib/app-settings";
import { DEFAULT_SETTINGS, SETTINGS_STORAGE_KEY, SHARED_KEYS, parseUserSettings, type UserSettings } from "@/lib/user-settings";
import { readKey, writeKey, type SettingsStorage } from "@/lib/settings-storage";

export const SETTINGS_BEFORE_FILE_KEY = "av.settings.before-file";
/** Marca separada de que as preferências já migraram; `done` no before-file só vira true com a foto migrada. */
export const SETTINGS_PREFS_MIGRATED_KEY = "av.settings.prefs-migrated";

export interface BeforeFile {
  settings: string | null;
  done: boolean;
}

function readStoredJson(storage: SettingsStorage, key: string): unknown {
  const raw = readKey(storage, key);
  if (raw === null) return null;
  try {
    return JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
}

export function writeBeforeFile(storage: SettingsStorage, record: BeforeFile): boolean {
  return writeKey(storage, SETTINGS_BEFORE_FILE_KEY, JSON.stringify(record));
}

export function parseBeforeFile(text: string | null): BeforeFile | null {
  if (text === null) return null;
  try {
    const parsed: unknown = JSON.parse(text);
    if (!isObject(parsed)) return null;
    const settings = typeof parsed.settings === "string" || parsed.settings === null ? parsed.settings : null;
    return { settings, done: parsed.done === true };
  } catch {
    return null;
  }
}

/** O objeto de onde as preferências antigas saem: `av.settings` ou, se ele não existir, as chaves `av.agent`/`av.autonomy`. */
export function oldSettingsSource(storage: SettingsStorage, text: string | null): Record<string, unknown> {
  if (text !== null) {
    try {
      const parsed: unknown = JSON.parse(text);
      if (isObject(parsed)) return parsed;
    } catch {
      // cai no legado abaixo
    }
  }
  return { agent: readStoredJson(storage, "av.agent"), autonomy: readStoredJson(storage, "av.autonomy") };
}

/** Lê av.settings (ou as chaves antigas) e completa com os padrões o que faltar. */
export function readInitialSettings(storage: SettingsStorage): UserSettings {
  return parseUserSettings(oldSettingsSource(storage, readKey(storage, SETTINGS_STORAGE_KEY)) as Partial<Record<keyof UserSettings, unknown>>);
}

export function allSharedFromText(storage: SettingsStorage, text: string | null): Record<string, unknown> {
  const parsed = parseUserSettings(oldSettingsSource(storage, text) as Partial<Record<keyof UserSettings, unknown>>);
  const fields: Record<string, unknown> = {};
  for (const key of SHARED_KEYS) fields[key] = parsed[key];
  return fields;
}

export function migrationFields(storage: SettingsStorage, oldText: string | null): Record<string, unknown> {
  const parsed = parseUserSettings(oldSettingsSource(storage, oldText) as Partial<Record<keyof UserSettings, unknown>>);
  const fields: Record<string, unknown> = {};
  for (const key of SHARED_KEYS) {
    if (JSON.stringify(parsed[key]) !== JSON.stringify(DEFAULT_SETTINGS[key])) fields[key] = parsed[key];
  }
  return fields;
}

export function readPrefsMigrated(storage: SettingsStorage, beforeFile: BeforeFile | null): boolean {
  if (beforeFile?.done === true) return true;
  return readKey(storage, SETTINGS_PREFS_MIGRATED_KEY) === "true";
}

export function storePrefsMigrated(storage: SettingsStorage): boolean {
  if (readKey(storage, SETTINGS_PREFS_MIGRATED_KEY) === "true") return true;
  return writeKey(storage, SETTINGS_PREFS_MIGRATED_KEY, "true");
}
