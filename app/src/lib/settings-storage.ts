// Leitura e escrita seguras das preferências no `localStorage` (ADR 0127): nenhuma falha de
// armazenamento derruba a tela; sem armazenamento, cai para um mapa em memória.
export interface SettingsStorage {
  readonly length: number;
  key(index: number): string | null;
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

function memoryStorage(): SettingsStorage {
  const values = new Map<string, string>();
  return {
    get length() { return values.size; },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => { values.set(key, value); },
    removeItem: (key) => { values.delete(key); },
  };
}

export function resolveStorage(given?: SettingsStorage | null): SettingsStorage {
  if (given === null) return memoryStorage();
  if (given) return given;
  try {
    if (typeof window !== "undefined" && window.localStorage) return window.localStorage;
  } catch {
    // janela privada / armazenamento bloqueado
  }
  try {
    if (typeof localStorage !== "undefined") return localStorage;
  } catch {
    // idem
  }
  return memoryStorage();
}

export function readKey(storage: SettingsStorage, key: string): string | null {
  try {
    return storage.getItem(key);
  } catch {
    return null;
  }
}

export function writeKey(storage: SettingsStorage, key: string, value: string): boolean {
  try {
    storage.setItem(key, value);
    return true;
  } catch {
    return false;
  }
}

export function removeKey(storage: SettingsStorage, key: string): void {
  try {
    storage.removeItem(key);
  } catch {
    // nada a fazer: sem armazenamento local
  }
}

export function allKeys(storage: SettingsStorage): string[] {
  const keys: string[] = [];
  try {
    for (let index = 0; index < storage.length; index++) {
      const key = storage.key(index);
      if (key) keys.push(key);
    }
  } catch {
    // sem listagem
  }
  return keys;
}
