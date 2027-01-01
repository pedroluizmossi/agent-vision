import { useSyncExternalStore } from "react";

/**
 * As edições de arquivos ainda não salvas, guardadas em `av.drafts` para sobreviver a trocar de aba, recarregar ou fechar o
 * app. Uma edição só existe enquanto é diferente do disco: desfazer tudo a apaga.
 *
 * Outras janelas do app dividem o armazenamento: cada uma grava só as chaves que mudou, sobre o que está lá, e recebe as
 * das outras pelo evento `storage`.
 */
export interface Draft {
  text: string;
  /** A versão do arquivo em que a edição se baseou; gravar por cima de outra dá conflito. */
  revision: string;
}

export interface DraftScope { kind: "task" | "project"; id: string }

export const DRAFTS_KEY = "av.drafts";
const WRITE_DELAY = 400;

const scopeKey = (scope: DraftScope) => `${scope.kind}:${scope.id}:`;
export const draftKey = (scope: DraftScope, path: string) => scopeKey(scope) + path;

let drafts: Map<string, Draft> | undefined;
/** As chaves que esta janela mudou e ainda não gravou. */
const unsaved = new Set<string>();
/** Arquivos em edição sem nada mudado ainda: vale só nesta visita. */
const editing = new Set<string>();
let stored = true;
let timer: ReturnType<typeof setTimeout> | undefined;
let version = 0;
const listeners = new Set<() => void>();

function readStored() {
  const found = new Map<string, Draft>();
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(DRAFTS_KEY) ?? "{}");
    for (const [key, value] of Object.entries(raw ?? {})) {
      const { text, revision } = (value ?? {}) as Partial<Draft>;
      if (typeof text === "string" && typeof revision === "string") found.set(key, { text, revision });
    }
  } catch {
    // Ilegível: recomeça vazio.
  }
  return found;
}

const load = () => (drafts ??= readStored());

/** O que está no armazenamento, com as mudanças desta janela por cima. */
function merged() {
  const all = readStored();
  for (const key of unsaved) {
    const draft = load().get(key);
    if (draft) all.set(key, draft);
    else all.delete(key);
  }
  return all;
}

function write() {
  clearTimeout(timer);
  timer = undefined;
  try {
    const all = merged();
    if (all.size) localStorage.setItem(DRAFTS_KEY, JSON.stringify(Object.fromEntries(all)));
    else localStorage.removeItem(DRAFTS_KEY);
    unsaved.clear();
    stored = true;
  } catch {
    // Sem espaço: as edições ficam na memória, e fechar a página pede confirmação.
    stored = false;
  }
}

function notify() {
  version += 1;
  for (const listener of listeners) listener();
}

function changed() {
  timer ??= setTimeout(write, WRITE_DELAY);
  notify();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const getDraft = (key: string) => load().get(key);

export function setDraft(key: string, draft: Draft | undefined) {
  if (draft) load().set(key, draft);
  else if (!load().delete(key)) return;
  unsaved.add(key);
  changed();
}

export function setEditing(key: string, on: boolean) {
  if (on) editing.add(key);
  else editing.delete(key);
  changed();
}

/** A aba fechou: a edição dela vai junto. */
export function dropDraft(key: string) {
  editing.delete(key);
  setDraft(key, undefined);
}

/** A tarefa ou o projeto saiu do app. */
export function forgetDrafts(scope: DraftScope) {
  for (const key of [...load().keys(), ...editing]) if (key.startsWith(scopeKey(scope))) dropDraft(key);
}

export const useDraft = (key: string) => useSyncExternalStore(subscribe, () => getDraft(key));
export const useEditing = (key: string) => useSyncExternalStore(subscribe, () => editing.has(key));

/** Quais caminhos têm edição por salvar. */
export function useHasDraft(scope: DraftScope) {
  useSyncExternalStore(subscribe, () => version);
  return (path: string) => load().has(draftKey(scope, path));
}

// Grava o que falta ao sair da página e, se não coube no armazenamento, pede confirmação antes de perder a edição.
window.addEventListener("beforeunload", (event) => {
  if (timer) write();
  if (!stored && load().size) event.preventDefault();
});
window.addEventListener("pagehide", () => { if (timer) write(); });

// Outra janela gravou. `key` nula: o armazenamento inteiro foi limpo.
window.addEventListener("storage", (event) => {
  if (!drafts || (event.key !== DRAFTS_KEY && event.key !== null)) return;
  drafts = merged();
  notify();
});

/** Volta ao que está no armazenamento, como ao reabrir o app (testes). */
export function resetFileDrafts() {
  clearTimeout(timer);
  timer = undefined;
  drafts = undefined;
  unsaved.clear();
  editing.clear();
  stored = true;
}
