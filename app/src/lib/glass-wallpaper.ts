// A foto de fundo do vidro: a do daemon, igual em todas as janelas (ADR 0127), e uma cópia local no IndexedDB
// (`av.appearance`), que a mostra na abertura e com o daemon parado. A foto mostrada é `shared` se o registro existir, senão a
// chave antiga `glass`, que nunca é apagada nem regravada e é a fonte da migração. Trocar ou remover pede o daemon.
import { useEffect } from "react";
import type { AppWallpaper, AppWallpaperSaved } from "@/api";
import { SettingsError, type SettingsAccess } from "./app-settings";
import type { UserSettings } from "./user-settings";

const DB_NAME = "av.appearance";
const STORE = "images";
const LEGACY_KEY = "glass";
const SHARED_KEY = "shared";
const MAX_BYTES = 12 * 1024 * 1024;
const TYPES = ["image/png", "image/jpeg", "image/webp"];

interface SharedRecord {
  version: string | null;
  photo: Blob | null;
}

/** Conteúdo decodificado da última leitura/troca: o Blob só é reaproveitado com o mesmo conteúdo. */
interface Decoded {
  data: string;
  type: string;
  photo: Blob;
}

type Listener = (photo: Blob | undefined) => void;

interface Observer {
  listener: Listener;
  last: Blob | null | undefined;
  has: boolean;
}

let backend: SettingsAccess | null = null;
let session = 0;
let shared: SharedRecord | null = null;
let current: Blob | null = null;
let loaded = false;
let loadPromise: Promise<void> | null = null;
let knownVersion: string | null | undefined = undefined;
let decoded: Decoded | null = null;
let changeSeq = 0;
let readChain: Promise<void> = Promise.resolve();
let readQueued = false;
let sharedWriteChain: Promise<void> = Promise.resolve();
let sharedWriteQueued = false;
const observers = new Set<Observer>();

function openImages(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === "undefined") {
      reject(new Error("IndexedDB indisponível"));
      return;
    }
    const request = indexedDB.open(DB_NAME, 1);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames?.contains(STORE)) db.createObjectStore(STORE);
    };
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
  });
}

async function readStored(key: string): Promise<unknown> {
  const db = await openImages();
  try {
    return await new Promise<unknown>((resolve, reject) => {
      const tx = db.transaction(STORE, "readonly");
      const request = tx.objectStore(STORE).get(key);
      tx.oncomplete = () => resolve(request?.result);
      tx.onabort = () => reject(tx.error ?? new Error("transação cancelada"));
      tx.onerror = () => reject(tx.error ?? new Error("falha ao ler"));
    });
  } finally {
    db.close();
  }
}

async function writeStored(key: string, value: unknown): Promise<void> {
  const db = await openImages();
  try {
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE, "readwrite");
      const images = tx.objectStore(STORE);
      if (value === null || value === undefined) images.delete(key);
      else images.put(value, key);
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(tx.error ?? new Error("transação cancelada"));
      tx.onerror = () => reject(tx.error ?? new Error("falha ao gravar"));
    });
  } finally {
    db.close();
  }
}

async function readGlass(): Promise<Blob | null> {
  const value = await readStored(LEGACY_KEY);
  return value instanceof Blob ? value : null;
}

async function readShared(): Promise<SharedRecord | null> {
  const value = await readStored(SHARED_KEY);
  if (!value || typeof value !== "object") return null;
  const record = value as { version?: unknown; photo?: unknown };
  if (record.version !== null && typeof record.version !== "string") return null;
  return { version: record.version, photo: record.photo instanceof Blob ? record.photo : null };
}

/** Fila de gravação de `shared`: escreve o registro atual da memória, em ordem; `null` apaga a chave. */
function persistShared(): Promise<void> {
  if (sharedWriteQueued) return sharedWriteChain;
  sharedWriteQueued = true;
  sharedWriteChain = sharedWriteChain.then(async () => {
    sharedWriteQueued = false;
    try {
      await writeStored(SHARED_KEY, shared);
    } catch {
      // Sem IndexedDB: a foto segue em memória.
    }
  });
  return sharedWriteChain;
}

function decodeBase64(data: string, type: string): Blob {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
  return new Blob([bytes], { type });
}

async function encodeBase64(blob: Blob): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  for (let index = 0; index < bytes.length; index += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  }
  return btoa(binary);
}

function deliver(observer: Observer) {
  if (!loaded) return;
  if (observer.has && observer.last === current) return;
  observer.last = current;
  observer.has = true;
  observer.listener(current ?? undefined);
}

function notifyAll() {
  for (const observer of [...observers]) deliver(observer);
}

function loadLocal(): Promise<void> {
  if (loadPromise) return loadPromise;
  const mySession = session;
  loadPromise = (async () => {
    let record: SharedRecord | null = null;
    let legacyPhoto: Blob | null = null;
    try {
      record = await readShared();
      if (mySession !== session) return;
      if (!record) {
        legacyPhoto = await readGlass().catch(() => null);
        if (mySession !== session) return;
      }
    } catch {
      record = null;
      legacyPhoto = null;
    }
    shared = record;
    current = record ? record.photo : legacyPhoto;
    loaded = true;
    notifyAll();
  })();
  return loadPromise;
}

function ensureLoaded(): Promise<void> {
  return loadPromise ?? loadLocal();
}

/** Liga o módulo ao mesmo acesso da sincronização. */
export function connectWallpaper(access: SettingsAccess) {
  session++;
  backend = access;
  shared = null;
  current = null;
  loaded = false;
  loadPromise = null;
  knownVersion = undefined;
  decoded = null;
  changeSeq++;
  void loadLocal();
}

/** Troca todo o estado em memória de uma vez, avisa os observadores e só depois grava `shared`. */
function commitState(record: SharedRecord, nextDecoded: Decoded | null, version: string | null): Promise<void> {
  changeSeq++;
  knownVersion = version;
  decoded = nextDecoded;
  shared = record;
  current = record.photo;
  notifyAll();
  return persistShared();
}

function decodedFor(data: AppWallpaper): { photo: Blob | null; next: Decoded | null } {
  if (data.data === null || data.type === null) return { photo: null, next: null };
  if (decoded && decoded.data === data.data && decoded.type === data.type) {
    return { photo: decoded.photo, next: decoded };
  }
  const photo = decodeBase64(data.data, data.type);
  return { photo, next: { data: data.data, type: data.type, photo } };
}

async function reconcile() {
  const mySession = session;
  await ensureLoaded();
  if (mySession !== session || !loaded || !backend) return;
  if (knownVersion === undefined) return;
  // Sem `shared`, versão nula não faz nada (a migração ainda pode mandar a `glass`).
  // Com `shared` (inclusive versão nula), só lê se a versão for outra.
  if (shared ? shared.version === knownVersion : knownVersion === null) return;
  if (observers.size === 0) return;
  const before = changeSeq;
  const versionAtStart = knownVersion;
  let data: AppWallpaper;
  try {
    data = await backend.wallpaperRead();
  } catch {
    // Falhou a leitura: a foto em cache continua; a próxima versão informada tenta de novo.
    return;
  }
  if (mySession !== session) return;
  if (before !== changeSeq) {
    // Uma troca ou remoção local terminou durante a leitura: descarta a resposta e confere de novo.
    void requestRead();
    return;
  }
  const nextKnown = knownVersion;
  if (nextKnown === undefined) return;
  const { photo, next } = decodedFor(data);
  const newer = nextKnown !== versionAtStart;
  // Se a sincronização informou outra versão durante a leitura, ela continua valendo para a nova conferência.
  void commitState({ version: data.version, photo }, next, newer ? nextKnown : data.version);
  if (newer) void requestRead();
}

function requestRead(): Promise<void> {
  if (readQueued) return readChain;
  readQueued = true;
  readChain = readChain.then(async () => {
    readQueued = false;
    try {
      await reconcile();
    } catch {
      // Falha ao ler ou decodificar: mantém a foto em cache.
    }
  });
  return readChain;
}

/** O daemon informou uma versão (inclusive quando igual à última): lê se houver observador. */
export function noteWallpaperVersion(version: string | null) {
  knownVersion = version;
  void requestRead();
}

export function observeWallpaper(onChange: Listener) {
  const observer: Observer = { listener: onChange, last: undefined, has: false };
  observers.add(observer);
  if (loaded) deliver(observer);
  else void ensureLoaded();
  void requestRead();
  return () => {
    observers.delete(observer);
  };
}

export async function wallpaper(): Promise<Blob | undefined> {
  await ensureLoaded();
  return current ?? undefined;
}

async function resizePhoto(file: File): Promise<Blob> {
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    const scale = Math.min(1, 2560 / Math.max(bitmap.width, bitmap.height));
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    canvas.getContext("2d")!.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    return await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error("Imagem incompatível")), "image/webp", 0.9));
  } finally {
    bitmap.close();
  }
}

function connected(): SettingsAccess {
  if (!backend) throw new SettingsError("offline", "a foto ainda não está ligada ao daemon");
  return backend;
}

export async function storeWallpaper(file: File) {
  if (file.size > MAX_BYTES || !TYPES.includes(file.type)) {
    throw new Error("Imagem incompatível");
  }
  const photo = await resizePhoto(file);
  await ensureLoaded();
  const data = await encodeBase64(photo);
  const result = await connected().wallpaperReplace(data);
  await commitState({ version: result.version, photo }, { data, type: photo.type || "image/webp", photo }, result.version);
}

export async function wallpaperRemove() {
  await ensureLoaded();
  const result = await connected().wallpaperRemove();
  await commitState({ version: result.version, photo: null }, null, result.version);
}

/** Migra a chave `glass` uma vez, só se ninguém escolheu nem removeu uma. Não toca em `glass`. */
export async function migrateWallpaper(): Promise<boolean> {
  await ensureLoaded();
  let glass: Blob | null;
  try {
    glass = await readGlass();
  } catch {
    return false;
  }
  if (!glass) return true;
  let data: string;
  try {
    data = await encodeBase64(glass);
  } catch {
    return false;
  }
  let result: AppWallpaperSaved;
  try {
    result = await connected().wallpaperReplace(data, true);
  } catch (error) {
    // Recusada uma vez, seria sempre; com o daemon fora, a próxima abertura repete.
    return error instanceof SettingsError && error.code === "invalid";
  }
  if (result.written) {
    await commitState({ version: result.version, photo: glass }, { data, type: glass.type || "image/webp", photo: glass }, result.version);
  } else {
    // Outra janela já escolheu ou removeu a foto: vale a dela.
    noteWallpaperVersion(result.version);
    await requestRead();
  }
  return true;
}

export function useGlassWallpaper({ preset, glassBackdrop }: UserSettings) {
  const active = glassBackdrop === "image" && preset.startsWith("glass");
  useEffect(() => {
    if (!active) return;
    let url: string | undefined;
    let shown: Blob | null | undefined;
    const style = document.documentElement.style;
    const clear = () => {
      style.removeProperty("--av-photo");
      if (url) URL.revokeObjectURL(url);
      url = undefined;
    };
    const unsubscribe = observeWallpaper(photo => {
      const next = photo instanceof Blob ? photo : null;
      if (shown !== undefined && next === shown) return;
      shown = next;
      clear();
      if (next) {
        url = URL.createObjectURL(next);
        style.setProperty("--av-photo", `url("${url}")`);
      }
    });
    return () => {
      unsubscribe();
      clear();
    };
  }, [active]);
}
