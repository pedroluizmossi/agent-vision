import { StrictMode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { GlassBackdrop } from "@/components/settings/GlassBackdrop";
import { createAppRouter } from "@/router";
import { setupDaemon } from "@/test/settings-app";
import type { AppSettings, AppWallpaper, AppWallpaperSaved } from "@/api";
import { SettingsError, type SettingsAccess } from "@/lib/app-settings";
import {
  connectWallpaper,
  migrateWallpaper,
  noteWallpaperVersion,
  observeWallpaper,
  storeWallpaper,
  useGlassWallpaper,
  wallpaper,
  wallpaperRemove,
} from "@/lib/glass-wallpaper";
import i18n from "@/lib/i18n";
import { SETTINGS_BEFORE_FILE_KEY, SETTINGS_PREFS_MIGRATED_KEY } from "@/lib/settings-migration";
import { createSettingsSync } from "@/lib/settings-sync";
import { SETTINGS_STORAGE_KEY, parseUserSettings, type UserSettings } from "@/lib/user-settings";

const settingsAccessMock = vi.hoisted(() => ({ next: null as null | (() => unknown) }));

vi.mock("@/lib/app-settings", async (original) => {
  const actual = await original<typeof import("@/lib/app-settings")>();
  return { ...actual, settingsAccess: () => settingsAccessMock.next!() };
});

const clone = <T,>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
const blobOf = (text: string, type = "image/webp") => new Blob([text], { type });
const base64Of = (text: string) => btoa(text);

async function settle() {
  for (let index = 0; index < 10; index++) await Promise.resolve();
}

async function waitForMicro(check: () => boolean) {
  for (let index = 0; index < 80 && !check(); index++) await Promise.resolve();
  expect(check()).toBe(true);
}

const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createIndexedDb(initial: Record<string, unknown> = {}) {
  const data = new Map<string, unknown>(Object.entries(initial));
  const control = { failOpen: false, failRead: false, failWrite: false, writeDelay: 0 };
  const db = {
    close() {},
    transaction() {
      const tx: { oncomplete: (() => void) | null; onabort: (() => void) | null; onerror: (() => void) | null; error: unknown } = {
        oncomplete: null, onabort: null, onerror: null, error: null,
      };
      let failure: Error | null = null;
      let delay = 0;
      let apply: (() => void) | null = null;
      const finish = () => {
        if (!failure && apply) apply();
        if (failure) {
          tx.error = failure;
          tx.onerror?.();
          tx.onabort?.();
        } else {
          tx.oncomplete?.();
        }
      };
      queueMicrotask(() => {
        if (delay > 0) setTimeout(finish, delay);
        else finish();
      });
      return Object.assign(tx, {
        objectStore: () => ({
          get(key: string) {
            const request: { result?: unknown } = {};
            if (control.failRead) failure = new Error("leitura falhou");
            else request.result = data.get(key);
            return request;
          },
          put(value: unknown, key: string) {
            delay = control.writeDelay;
            if (control.failWrite) failure = new Error("escrita falhou");
            else apply = () => data.set(key, value);
          },
          delete(key: string) {
            delay = control.writeDelay;
            if (control.failWrite) failure = new Error("escrita falhou");
            else apply = () => data.delete(key);
          },
        }),
      });
    },
  };
  const indexedDB = {
    open() {
      const request: { result?: unknown; error?: unknown; onsuccess?: () => void; onerror?: () => void; onupgradeneeded?: () => void } = {};
      queueMicrotask(() => {
        if (control.failOpen) {
          request.error = new Error("open falhou");
          request.onerror?.();
        } else {
          request.result = db;
          request.onsuccess?.();
        }
      });
      return request;
    },
  };
  return { data, control, indexedDB };
}

function installIndexedDb(initial: Record<string, unknown> = {}) {
  const fake = createIndexedDb(initial);
  vi.stubGlobal("indexedDB", fake.indexedDB);
  return fake;
}

function createBackend(initial?: Record<string, unknown>, initialPhoto: { data?: string | null; version?: string | null } = {}) {
  let settings: Record<string, unknown> = initial ? clone(initial) : {};
  let present = initial !== undefined;
  let version: string | null = present ? "v1" : null;
  let seq = present ? 1 : 0;
  let photoVersion: string | null = initialPhoto.version ?? (initialPhoto.data ? "w1" : null);
  let photoData: string | null = initialPhoto.data ?? null;
  let photoType: string | null = photoData ? "image/webp" : null;
  let replaceSeq = 0;
  const control = {
    failRead: null as unknown,
    failReplace: null as unknown,
    failRemove: null as unknown,
  };
  const snapshot = (saved: boolean): AppSettings => ({
    saved, settings: clone(settings), version, wallpaper: photoVersion,
  });
  const read = vi.fn(async () => snapshot(present));
  const merge = vi.fn(async (set: Record<string, unknown>): Promise<AppSettings> => {
    const saved = present;
    let changed = false;
    for (const [key, value] of Object.entries(set)) {
      if (JSON.stringify(settings[key]) !== JSON.stringify(value)) {
        settings[key] = clone(value);
        changed = true;
      }
    }
    if (!present && Object.keys(set).length > 0) {
      present = true;
      changed = true;
    }
    if (changed) version = `v${++seq}`;
    return snapshot(saved);
  });
  const fill = vi.fn(async (set: Record<string, unknown>) => {
    const saved = present;
    const added: string[] = [];
    for (const [key, value] of Object.entries(set)) {
      if (!(key in settings)) {
        settings[key] = clone(value);
        added.push(key);
      }
    }
    if (added.length > 0) {
      present = true;
      version = `v${++seq}`;
    }
    return snapshot(saved);
  });
  const wallpaperRead = vi.fn(async (): Promise<AppWallpaper> => {
    if (control.failRead) throw control.failRead;
    return { version: photoVersion, type: photoData ? photoType : null, data: photoData };
  });
  const wallpaperReplace = vi.fn(async (data: string, onlyIfAbsent?: boolean): Promise<AppWallpaperSaved> => {
    if (control.failReplace) throw control.failReplace;
    if (onlyIfAbsent && photoVersion !== null) return { version: photoVersion, written: false };
    photoData = data;
    photoType = "image/webp";
    photoVersion = `wr${++replaceSeq}`;
    return { version: photoVersion, written: true };
  });
  const wallpaperRemove = vi.fn(async (): Promise<AppWallpaperSaved> => {
    if (control.failRemove) throw control.failRemove;
    photoData = null;
    photoType = null;
    photoVersion = `wr${++replaceSeq}`;
    return { version: photoVersion, written: true };
  });
  const access: SettingsAccess = {
    read,
    merge,
    fill,
    wallpaperRead,
    wallpaperReplace,
    wallpaperRemove,
  };
  return {
    access,
    control,
    mocks: { read, merge, fill, wallpaperRead, wallpaperReplace, wallpaperRemove },
    file: {
      get settings() { return settings; },
      get version() { return version; },
      get wallpaper() { return photoVersion; },
      setPhoto(data: string | null, nextVersion: string | null) {
        photoData = data;
        photoType = data ? "image/webp" : null;
        photoVersion = nextVersion;
      },
      setExternal(next: Record<string, unknown>) {
        settings = clone(next);
        present = true;
        version = `v${++seq}`;
      },
      deleteFile() {
        settings = {};
        present = false;
        version = null;
      },
    },
  };
}

class FakeStorage {
  readonly map = new Map<string, string>();
  get length() { return this.map.size; }
  key(index: number) { return [...this.map.keys()][index] ?? null; }
  getItem(key: string) { return this.map.get(key) ?? null; }
  setItem(key: string, value: string) { this.map.set(key, value); }
  removeItem(key: string) { this.map.delete(key); }
}

function migratedStorage(settings: Record<string, unknown>) {
  const storage = new FakeStorage();
  storage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(settings));
  storage.setItem(SETTINGS_BEFORE_FILE_KEY, JSON.stringify({ settings: JSON.stringify(settings), done: true }));
  storage.setItem(SETTINGS_PREFS_MIGRATED_KEY, "true");
  return storage;
}

function stubImage(produced: () => Blob) {
  vi.stubGlobal("createImageBitmap", vi.fn(async () => ({ width: 2000, height: 1000, close: vi.fn() })));
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: vi.fn() } as unknown as CanvasRenderingContext2D);
  if (!HTMLCanvasElement.prototype.toBlob) {
    Object.defineProperty(HTMLCanvasElement.prototype, "toBlob", { configurable: true, writable: true, value: () => undefined });
  }
  vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation((callback) => callback(produced()));
}

afterEach(async () => {
  cleanup();
  document.documentElement.style.removeProperty("--av-photo");
  localStorage.clear();
  settingsAccessMock.next = null;
  await i18n.changeLanguage("pt-BR");
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("troca externa da foto aparece sem recarregar e remoção externa some", async () => {
  const idb = installIndexedDb();
  const backend = createBackend({ theme: "dark" }, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  const storage = migratedStorage({ theme: "dark" });
  const sync = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
  });
  sync.start();
  await sync.check();
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));
  expect(await (photos.at(-1) as Blob).text()).toBe("foto1");

  backend.file.setPhoto(base64Of("foto2"), "w2");
  await sync.check();
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto2"));
  expect((idb.data.get("shared") as { version: string }).version).toBe("w2");

  backend.file.setPhoto(null, "w3");
  await sync.check();
  await waitFor(() => expect(photos.at(-1)).toBeUndefined());
  expect(idb.data.get("shared")).toEqual({ version: "w3", photo: null });

  sync.stop();
  unsubscribe();
});

test("troca informada junto da resposta de um merge ou de um read aparece", async () => {
  installIndexedDb();
  const backend = createBackend({ theme: "dark" }, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  const storage = migratedStorage({ theme: "dark" });
  const sync = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
  });
  sync.start();
  await sync.check();
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));

  // Merge: a foto já tinha mudado; a resposta do merge traz a versão nova.
  backend.file.setPhoto(base64Of("foto2"), "w2");
  sync.change({ accent: "pink" });
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto2"));

  // Read: a foto e uma preferência mudam juntas; a resposta do read traz a versão nova.
  backend.file.setPhoto(base64Of("foto3"), "w3");
  backend.file.setExternal({ theme: "light" });
  await sync.check();
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto3"));

  sync.stop();
  unsubscribe();
});

test("troca com a janela fechada só é lida quando surge um observador", async () => {
  installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto2"), version: "w2" });
  connectWallpaper(backend.access);
  noteWallpaperVersion("w2");
  await settle();
  expect(backend.mocks.wallpaperRead).not.toHaveBeenCalled();

  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));
  expect(await (photos.at(-1) as Blob).text()).toBe("foto2");
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(1);
  unsubscribe();
});

test("arquivo ausente com registro shared grava versão nula e some; sem registro, não faz nada", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));

  backend.file.setPhoto(null, null);
  noteWallpaperVersion(null);
  await waitFor(() => expect(photos.at(-1)).toBeUndefined());
  expect(idb.data.get("shared")).toEqual({ version: null, photo: null });
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(1);
  unsubscribe();

  // Sem registro shared e sem arquivo: só lembra; a migração ainda pode mandar a chave glass.
  const plain = installIndexedDb({ glass: blobOf("foto-glass") });
  const other = createBackend({});
  connectWallpaper(other.access);
  noteWallpaperVersion(null);
  await settle();
  expect(other.mocks.wallpaperRead).not.toHaveBeenCalled();
  expect(plain.data.has("shared")).toBe(false);
});

test("na abertura mostra a cópia local sem esperar o arquivo", async () => {
  installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto-arquivo"), version: "w2" });
  const gate = deferred<AppWallpaper>();
  backend.mocks.wallpaperRead.mockImplementationOnce(() => gate.promise);
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));
  expect(await (photos.at(-1) as Blob).text()).toBe("foto1");
  expect(backend.mocks.wallpaperRead).not.toHaveBeenCalled();
  unsubscribe();
});

test("glassBackdrop image chegando depois da foto a lê e mostra", async () => {
  installIndexedDb();
  const backend = createBackend({}, { data: base64Of("foto"), version: "w1" });
  connectWallpaper(backend.access);
  vi.spyOn(URL, "createObjectURL").mockImplementation(() => "blob:depois");
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
  const gradient = parseUserSettings({ preset: "glass", glassBackdrop: "gradient" });
  const image = parseUserSettings({ preset: "glass", glassBackdrop: "image" });
  const { rerender } = renderHook((settings: UserSettings) => useGlassWallpaper(settings), { initialProps: gradient });
  noteWallpaperVersion("w1");
  await settle();
  expect(backend.mocks.wallpaperRead).not.toHaveBeenCalled();
  rerender(image);
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:depois"));
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(1);
});

test("se o arquivo não puder ser lido, a foto em cache continua e a próxima versão tenta de novo", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto2"), version: "w2" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));
  expect(await (photos.at(-1) as Blob).text()).toBe("foto1");

  backend.control.failRead = new SettingsError("io", "ilegível");
  const before = photos.length;
  noteWallpaperVersion("w2");
  await settle();
  await settle();
  expect(photos).toHaveLength(before);
  expect(await (photos.at(-1) as Blob).text()).toBe("foto1");
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");

  backend.control.failRead = null;
  noteWallpaperVersion("w2");
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto2"));
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(2);
  unsubscribe();
});

test("a foto da chave glass continua aparecendo quando o arquivo não responde", async () => {
  installIndexedDb({ glass: blobOf("foto-glass") });
  const backend = createBackend({}, { data: base64Of("foto-arquivo"), version: "w1" });
  backend.control.failRead = new SettingsError("io", "ilegível");
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));
  noteWallpaperVersion("w1");
  await settle();
  await settle();
  expect(await (photos.at(-1) as Blob).text()).toBe("foto-glass");
  unsubscribe();
});

test("descarta a resposta de uma leitura que começou antes de uma troca local", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto-arquivo"), version: "w2" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto1"));

  const gate = deferred<AppWallpaper>();
  backend.mocks.wallpaperRead.mockImplementationOnce(() => gate.promise);
  noteWallpaperVersion("w2");
  await settle();
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(1);

  stubImage(() => blobOf("foto-local"));
  await storeWallpaper(new File(["foto-local"], "local.webp", { type: "image/webp" }));
  const saved = idb.data.get("shared") as { version: string; photo: Blob };
  expect(await saved.photo.text()).toBe("foto-local");

  await act(async () => { gate.resolve({ version: "w2", type: "image/webp", data: base64Of("foto-arquivo") }); });
  await settle();
  await settle();
  // A foto antiga nunca é entregue aos observadores, nem por um instante.
  const delivered = await Promise.all(photos.filter((photo): photo is Blob => photo instanceof Blob).map((photo) => photo.text()));
  expect(delivered).not.toContain("foto-arquivo");
  expect(delivered.at(-1)).toBe("foto-local");
  expect(await (photos.at(-1) as Blob).text()).toBe("foto-local");
  expect((idb.data.get("shared") as { version: string }).version).toBe(saved.version);
  unsubscribe();
});

test("troca com o IndexedDB lento mostra a foto nova e a conferência no meio não guarda a antiga", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({ preset: "glass", glassBackdrop: "image" }, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto1"));
  const sync = createSettingsSync({
    access: backend.access,
    storage: migratedStorage({ preset: "glass", glassBackdrop: "image" }),
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
  });
  sync.start();
  await sync.check();

  idb.control.writeDelay = 500;
  stubImage(() => blobOf("foto2"));
  const initialPhoto = photos.at(-1);
  const storing = storeWallpaper(new File(["foto2"], "foto2.webp", { type: "image/webp" }));
  await waitForMicro(() => backend.file.wallpaper === "wr1");
  await settle();
  // Depois da resposta do gravador a tela já é a foto nova, antes do IndexedDB terminar.
  expect(photos.at(-1)).not.toBe(initialPhoto);
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");
  // Conferência no meio da gravação lenta.
  await sync.check();
  expect(photos.at(-1)).not.toBe(initialPhoto);
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");
  await storing;
  await sleep(30);
  const saved = idb.data.get("shared") as { version: string; photo: Blob };
  expect(saved.version).toBe("wr1");
  expect(await saved.photo.text()).toBe("foto2");
  expect(await (photos.at(-1) as Blob).text()).toBe("foto2");

  // Recarregar mostra a foto nova.
  connectWallpaper(backend.access);
  expect(await (await wallpaper())!.text()).toBe("foto2");
  sync.stop();
  unsubscribe();
});

test("remoção com o IndexedDB lento some da tela antes de gravar", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({ preset: "glass", glassBackdrop: "image" }, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto1"));
  const sync = createSettingsSync({
    access: backend.access,
    storage: migratedStorage({ preset: "glass", glassBackdrop: "image" }),
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
  });
  sync.start();
  await sync.check();

  idb.control.writeDelay = 500;
  const removing = wallpaperRemove();
  await waitForMicro(() => backend.file.wallpaper === "wr1");
  await settle();
  expect(photos.at(-1)).toBeUndefined();
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");
  await sync.check();
  expect(photos.at(-1)).toBeUndefined();
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");
  await removing;
  await sleep(30);
  expect(idb.data.get("shared")).toEqual({ version: "wr1", photo: null });
  expect(photos.at(-1)).toBeUndefined();
  sync.stop();
  unsubscribe();
});

test("versão nula atrasada com o arquivo presente não apaga a foto; arquivo apagado some", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto1"));

  stubImage(() => blobOf("foto-nova"));
  await storeWallpaper(new File(["foto-nova"], "nova.webp", { type: "image/webp" }));
  await waitFor(async () => expect(await (photos.at(-1) as Blob).text()).toBe("foto-nova"));
  expect(photos.every((photo) => photo !== undefined)).toBe(true);

  // A resposta antiga de version(null) chega depois da troca, com o arquivo ainda presente.
  noteWallpaperVersion(null);
  await settle();
  await settle();
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(1);
  expect(photos.every((photo) => photo !== undefined)).toBe(true);
  expect(await (photos.at(-1) as Blob).text()).toBe("foto-nova");
  expect((idb.data.get("shared") as { version: string }).version).toBe("wr1");

  // Arquivo apagado de verdade: a leitura devolve versão nula e sem dados, e a foto some.
  backend.file.setPhoto(null, null);
  noteWallpaperVersion(null);
  await waitFor(() => expect(photos.at(-1)).toBeUndefined());
  expect(backend.mocks.wallpaperRead).toHaveBeenCalledTimes(2);
  expect(idb.data.get("shared")).toEqual({ version: null, photo: null });
  unsubscribe();
});

test("falha ao gravar ou remover mantém a foto anterior e o registro", async () => {
  const idb = installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  await waitFor(() => expect(photos.at(-1)).toBeInstanceOf(Blob));
  const before = photos.length;

  stubImage(() => blobOf("foto-nova"));
  backend.control.failReplace = new SettingsError("io", "disco");
  await expect(storeWallpaper(new File(["nova"], "nova.webp", { type: "image/webp" }))).rejects.toBeInstanceOf(SettingsError);
  expect(photos).toHaveLength(before);
  expect(await (photos.at(-1) as Blob).text()).toBe("foto1");
  expect(await (idb.data.get("shared") as { photo: Blob }).photo.text()).toBe("foto1");
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");
  expect(backend.file.wallpaper).toBe("w1");

  backend.control.failRemove = new SettingsError("io", "disco");
  await expect(wallpaperRemove()).rejects.toBeInstanceOf(SettingsError);
  expect(await (photos.at(-1) as Blob).text()).toBe("foto1");
  expect((idb.data.get("shared") as { version: string }).version).toBe("w1");
  unsubscribe();
});

const messages = {
  "pt-BR": {
    choose: "Escolher imagem",
    remove: "Excluir imagem",
    error: "Não foi possível guardar a imagem. Confira se o daemon está no ar e use PNG, JPEG ou WebP de até 12 MB.",
  },
  en: {
    choose: "Choose image",
    remove: "Delete image",
    error: "Unable to save the image. Check that the daemon is running and use a PNG, JPEG or WebP up to 12 MB.",
  },
} as const;

function WallpaperHarness({ settings, onUpdate }: { settings: UserSettings; onUpdate: (patch: Partial<UserSettings>) => void }) {
  useGlassWallpaper(settings);
  return <GlassBackdrop settings={settings} update={onUpdate} disabled={false} label="Fundo do vidro" />;
}

for (const language of ["pt-BR", "en"] as const) {
  test(`gravação que falha mantém a foto anterior e mostra o aviso em ${language}`, async () => {
    await i18n.changeLanguage(language);
    installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
    const backend = createBackend({}, { data: base64Of("foto1"), version: "w1" });
    backend.control.failReplace = new SettingsError("io", "disco");
    connectWallpaper(backend.access);
    stubImage(() => blobOf("foto-nova"));
    vi.spyOn(URL, "createObjectURL").mockImplementation(() => "blob:anterior");
    vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
    const update = vi.fn();
    render(<WallpaperHarness settings={parseUserSettings({ preset: "glass", glassBackdrop: "image" })} onUpdate={update} />);
    expect(await screen.findByRole("button", { name: messages[language].remove })).toBeTruthy();
    const photoBefore = document.documentElement.style.getPropertyValue("--av-photo");
    expect(photoBefore).toContain("blob:anterior");

    fireEvent.change(screen.getByLabelText(messages[language].choose), {
      target: { files: [new File(["nova"], "nova.webp", { type: "image/webp" })] },
    });
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe(messages[language].error);
    expect(screen.getByRole("button", { name: messages[language].remove })).toBeTruthy();
    expect(document.documentElement.style.getPropertyValue("--av-photo")).toBe(photoBefore);
    expect(update).not.toHaveBeenCalled();
  });
}

test("libera cada URL blob antiga ao trocar, remover, desligar o tema e desmontar", async () => {
  installIndexedDb({ shared: { version: "w1", photo: blobOf("foto1") } });
  const backend = createBackend({}, { data: base64Of("foto1"), version: "w1" });
  connectWallpaper(backend.access);
  let created = 0;
  const createdUrls: string[] = [];
  const revoked: string[] = [];
  vi.spyOn(URL, "createObjectURL").mockImplementation(() => {
    const url = `blob:test-${++created}`;
    createdUrls.push(url);
    return url;
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url: string) => { revoked.push(url); });
  const active = parseUserSettings({ preset: "glass", glassBackdrop: "image" });
  const inactive = parseUserSettings({ preset: "glass", glassBackdrop: "gradient" });
  const { rerender, unmount } = renderHook((settings: UserSettings) => useGlassWallpaper(settings), { initialProps: active });
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:test-1"));
  expect(createdUrls).toEqual(["blob:test-1"]);

  // Versão igual: nada muda, nenhuma URL nova.
  await act(async () => { noteWallpaperVersion("w1"); await settle(); });
  expect(createdUrls).toEqual(["blob:test-1"]);

  // Troca externa: revoga a antiga e cria a nova.
  backend.file.setPhoto(base64Of("foto2"), "w2");
  await act(async () => { noteWallpaperVersion("w2"); await settle(); });
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:test-2"));
  expect(createdUrls).toEqual(["blob:test-1", "blob:test-2"]);
  expect(revoked).toEqual(["blob:test-1"]);

  // Versão nova com o mesmo conteúdo: sem troca de foto, sem URL nova.
  backend.file.setPhoto(base64Of("foto2"), "w3");
  await act(async () => { noteWallpaperVersion("w3"); await settle(); });
  expect(createdUrls).toEqual(["blob:test-1", "blob:test-2"]);
  expect(revoked).toEqual(["blob:test-1"]);

  // Remoção local: some e revoga.
  await act(async () => { await wallpaperRemove(); await settle(); });
  expect(document.documentElement.style.getPropertyValue("--av-photo")).toBe("");
  expect(revoked).toEqual(["blob:test-1", "blob:test-2"]);

  // Nova foto e desligar o tema: revoga ao sair.
  backend.file.setPhoto(base64Of("foto3"), "w4");
  await act(async () => { noteWallpaperVersion("w4"); await settle(); });
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:test-3"));
  rerender(inactive);
  expect(document.documentElement.style.getPropertyValue("--av-photo")).toBe("");
  expect(revoked).toEqual(["blob:test-1", "blob:test-2", "blob:test-3"]);

  // Religar e desmontar: revoga ao desmontar.
  rerender(active);
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:test-4"));
  unmount();
  expect(document.documentElement.style.getPropertyValue("--av-photo")).toBe("");
  expect(revoked).toEqual(["blob:test-1", "blob:test-2", "blob:test-3", "blob:test-4"]);
});

test("com o daemon parado, a foto local continua e trocar ou remover diz que não deu", async () => {
  const idb = installIndexedDb({ glass: blobOf("foto-glass") });
  const backend = createBackend({});
  const stopped = new SettingsError("offline", "sem resposta");
  backend.control.failReplace = stopped;
  backend.control.failRemove = stopped;
  connectWallpaper(backend.access);
  stubImage(() => blobOf("foto-nova"));
  await expect(storeWallpaper(new File(["nova"], "nova.webp", { type: "image/webp" }))).rejects.toBe(stopped);
  await expect(wallpaperRemove()).rejects.toBe(stopped);
  expect(await migrateWallpaper()).toBe(false);
  expect(await (await wallpaper())!.text()).toBe("foto-glass");
  expect(idb.data.has("shared")).toBe(false);
});

test("migra a foto de glass uma vez, só se ausente, e preserva glass", async () => {
  const glass = blobOf("foto-glass");
  const idb = installIndexedDb({ glass });
  const backend = createBackend({ theme: "dark" });
  connectWallpaper(backend.access);
  const storage = new FakeStorage();
  storage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ theme: "dark" }));
  const sync = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
    migrateWallpaper,
  });
  sync.start();
  await sync.check();
  expect(backend.mocks.wallpaperReplace).toHaveBeenCalledTimes(1);
  expect(backend.mocks.wallpaperReplace).toHaveBeenCalledWith(base64Of("foto-glass"), true);
  expect(JSON.parse(storage.getItem(SETTINGS_BEFORE_FILE_KEY)!)).toEqual({ settings: JSON.stringify({ theme: "dark" }), done: true });
  expect(idb.data.get("glass")).toBe(glass);
  expect((idb.data.get("shared") as { version: string; photo: Blob }).photo).toBe(glass);
  expect(await (await wallpaper())!.text()).toBe("foto-glass");
  sync.stop();

  // Abertura seguinte, com a mesma cópia local e o arquivo já existente: não migra de novo.
  backend.mocks.wallpaperReplace.mockClear();
  const second = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
    migrateWallpaper,
  });
  second.start();
  await second.check();
  expect(backend.mocks.wallpaperReplace).not.toHaveBeenCalled();
  expect(idb.data.get("glass")).toBe(glass);
  second.stop();
});

test("migração com foto já no arquivo não a sobrescreve e mostra a do arquivo", async () => {
  const glass = blobOf("foto-glass");
  const idb = installIndexedDb({ glass });
  const backend = createBackend({}, { data: base64Of("foto-arquivo"), version: "w-file" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  expect(await migrateWallpaper()).toBe(true);
  expect(backend.mocks.wallpaperReplace).toHaveBeenCalledWith(base64Of("foto-glass"), true);
  expect(await (photos.at(-1) as Blob).text()).toBe("foto-arquivo");
  expect((idb.data.get("shared") as { version: string }).version).toBe("w-file");
  expect(idb.data.get("glass")).toBe(glass);
  unsubscribe();
});

test("remoção feita antes por outra origem não é desfeita pela migração", async () => {
  const glass = blobOf("foto-glass");
  const idb = installIndexedDb({ glass });
  const backend = createBackend({ theme: "dark" }, { data: null, version: "w-empty" });
  connectWallpaper(backend.access);
  const photos: (Blob | undefined)[] = [];
  const unsubscribe = observeWallpaper((photo) => photos.push(photo));
  const storage = new FakeStorage();
  storage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ theme: "dark" }));
  const sync = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
    migrateWallpaper,
  });
  sync.start();
  await sync.check();
  expect(backend.mocks.wallpaperReplace).toHaveBeenCalledWith(base64Of("foto-glass"), true);
  expect(photos.at(-1)).toBeUndefined();
  expect(idb.data.get("shared")).toEqual({ version: "w-empty", photo: null });
  expect(idb.data.get("glass")).toBe(glass);
  sync.stop();
  unsubscribe();
});

test("migração que falha não marca done e a abertura seguinte repete", async () => {
  const glass = blobOf("foto-glass");
  const idb = installIndexedDb({ glass });
  const backend = createBackend({ theme: "dark" });
  connectWallpaper(backend.access);
  backend.control.failReplace = new SettingsError("io", "disco");
  const storage = new FakeStorage();
  storage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ theme: "dark" }));
  const first = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
    migrateWallpaper,
  });
  first.start();
  await first.check();
  expect(backend.mocks.wallpaperReplace).toHaveBeenCalledTimes(1);
  expect(JSON.parse(storage.getItem(SETTINGS_BEFORE_FILE_KEY)!).done).toBe(false);
  expect(idb.data.get("glass")).toBe(glass);
  first.stop();

  backend.control.failReplace = null;
  const second = createSettingsSync({
    access: backend.access,
    storage,
    onSettings: () => undefined,
    onWallpaper: noteWallpaperVersion,
    migrateWallpaper,
  });
  second.start();
  await second.check();
  expect(JSON.parse(storage.getItem(SETTINGS_BEFORE_FILE_KEY)!).done).toBe(true);
  expect(backend.mocks.wallpaperReplace).toHaveBeenCalledTimes(2);
  expect(idb.data.get("glass")).toBe(glass);
  second.stop();
});

test("no StrictMode a foto e a sincronização usam o mesmo acesso", async () => {
  const backends: ReturnType<typeof createBackend>[] = [];
  settingsAccessMock.next = () => {
    const backend = createBackend({ preset: "glass", glassBackdrop: "image", theme: "dark" }, { data: base64Of("foto"), version: "w1" });
    backends.push(backend);
    return backend.access;
  };
  setupDaemon();
  installIndexedDb();
  connectWallpaper(createBackend().access);
  // Observador de fora do React: sobrevive aos dois `connectWallpaper` do efeito no StrictMode.
  const seen: (Blob | undefined)[] = [];
  const unsubscribeSeen = observeWallpaper((photo) => seen.push(photo));
  const settings = { preset: "glass", glassBackdrop: "image", language: "pt-BR", theme: "dark" };
  localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(settings));
  localStorage.setItem(SETTINGS_BEFORE_FILE_KEY, JSON.stringify({ settings: JSON.stringify(settings), done: true }));
  localStorage.setItem(SETTINGS_PREFS_MIGRATED_KEY, "true");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(
    <StrictMode>
      <QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>
    </StrictMode>,
  );
  const syncCalls = (backend: ReturnType<typeof createBackend>) =>
    backend.mocks.read.mock.calls.length
    + backend.mocks.merge.mock.calls.length
    + backend.mocks.fill.mock.calls.length;
  await waitFor(() => {
    expect(backends.some((backend) => syncCalls(backend) > 0)).toBe(true);
    expect(backends.some((backend) => backend.mocks.wallpaperRead.mock.calls.length > 0)).toBe(true);
  });
  const usedSync = backends.filter((backend) => syncCalls(backend) > 0);
  const usedPhoto = backends.filter((backend) => backend.mocks.wallpaperRead.mock.calls.length > 0);
  expect(backends.length).toBeGreaterThanOrEqual(2);
  expect(usedSync).toHaveLength(1);
  expect(usedPhoto).toEqual(usedSync);
  await waitFor(async () => expect(await (seen.at(-1) as Blob).text()).toBe("foto"));
  unsubscribeSeen();
});

test("migração sem foto devolve true; recusada também; io e IndexedDB quebrado repetem", async () => {
  const emptyBackend = createBackend({});
  installIndexedDb();
  connectWallpaper(emptyBackend.access);
  expect(await migrateWallpaper()).toBe(true);
  expect(emptyBackend.mocks.wallpaperReplace).not.toHaveBeenCalled();

  {
    const glass = blobOf("foto");
    const idb = installIndexedDb({ glass });
    const backend = createBackend({});
    backend.control.failReplace = new SettingsError("invalid", "recusado");
    connectWallpaper(backend.access);
    expect(await migrateWallpaper()).toBe(true);
    expect(backend.mocks.wallpaperReplace).toHaveBeenCalledWith(base64Of("foto"), true);
    expect(idb.data.get("glass")).toBe(glass);
  }

  const glass = blobOf("foto");
  installIndexedDb({ glass });
  const ioBackend = createBackend({});
  ioBackend.control.failReplace = new SettingsError("io", "disco");
  connectWallpaper(ioBackend.access);
  expect(await migrateWallpaper()).toBe(false);

  const broken = installIndexedDb({ glass });
  broken.control.failOpen = true;
  const brokenBackend = createBackend({});
  connectWallpaper(brokenBackend.access);
  expect(await migrateWallpaper()).toBe(false);
});
