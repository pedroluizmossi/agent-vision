// Pendentes das preferências compartilhadas (ADR 0127): uma mudança por campo, guardada no
// `localStorage` ou, sem espaço, na memória da página até caber.
import { isObject } from "@/lib/app-settings";
import { isSharedSettingKey, type SharedSettingKey } from "@/lib/user-settings";
import { allKeys, readKey, removeKey, writeKey, type SettingsStorage } from "@/lib/settings-storage";

export const SETTINGS_PENDING_PREFIX = "av.settings.pending.";

export interface PendingRecord {
  id: string;
  at: number;
  field: SharedSettingKey;
  value: unknown;
  /** Chave no `localStorage` (`av.settings.pending.<id>`), ou `null` quando só existe na memória. */
  key: string | null;
}

function parsePending(text: string, id: string, key: string): PendingRecord | null {
  try {
    const parsed: unknown = JSON.parse(text);
    if (!isObject(parsed)) return null;
    if (typeof parsed.field !== "string" || !isSharedSettingKey(parsed.field)) return null;
    if (typeof parsed.at !== "number" || !Number.isFinite(parsed.at)) return null;
    if (!Object.prototype.hasOwnProperty.call(parsed, "value")) return null;
    return { id, at: parsed.at, field: parsed.field, value: parsed.value, key };
  } catch {
    return null;
  }
}

export function createPending(storage: SettingsStorage, memory: Map<string, PendingRecord>, record: PendingRecord): boolean {
  const key = SETTINGS_PENDING_PREFIX + record.id;
  const text = JSON.stringify({ at: record.at, field: record.field, value: record.value });
  if (writeKey(storage, key, text)) return true;
  memory.set(record.id, record);
  return false;
}

export function confirmPendingAccess(storage: SettingsStorage, memory: Map<string, PendingRecord>): void {
  for (const record of [...memory.values()]) {
    if (record.key !== null) continue;
    const key = SETTINGS_PENDING_PREFIX + record.id;
    if (writeKey(storage, key, JSON.stringify({ at: record.at, field: record.field, value: record.value }))) {
      memory.delete(record.id);
    }
  }
}

export function scanPendings(storage: SettingsStorage, memory: Map<string, PendingRecord>): PendingRecord[] {
  const entries: PendingRecord[] = [];
  const seen = new Set<string>();
  for (const key of allKeys(storage)) {
    if (!key.startsWith(SETTINGS_PENDING_PREFIX)) continue;
    const id = key.slice(SETTINGS_PENDING_PREFIX.length);
    const text = readKey(storage, key);
    if (text === null) continue;
    const record = parsePending(text, id, key);
    if (!record) continue;
    entries.push(record);
    seen.add(id);
  }
  for (const record of memory.values()) {
    if (seen.has(record.id)) continue;
    entries.push(record);
  }
  return entries;
}

export function latestByField(entries: readonly PendingRecord[]): Map<SharedSettingKey, PendingRecord> {
  const latest = new Map<SharedSettingKey, PendingRecord>();
  for (const entry of entries) {
    const current = latest.get(entry.field);
    if (!current || entry.at > current.at || (entry.at === current.at && entry.id > current.id)) {
      latest.set(entry.field, entry);
    }
  }
  return latest;
}

export function removePendingRecords(storage: SettingsStorage, memory: Map<string, PendingRecord>, records: readonly PendingRecord[]): void {
  for (const record of records) {
    if (record.key) removeKey(storage, record.key);
    memory.delete(record.id);
  }
}
