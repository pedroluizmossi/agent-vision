import { createContext, useContext, useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import type { Task, TaskFile } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";

export type FileMode = "diff" | "edit";

export interface FileTab {
  path: string;
  mode: FileMode;
  /** Linha a mostrar ao abrir (link de stack trace); `at` muda a cada pedido, para repetir a mesma linha. */
  goto?: { line: number; at: number };
}

export interface Workspace {
  filesOpen: boolean;
  message: string;
  tab: string;
  /** Arquivos abertos no editor, na ordem das abas. */
  files: FileTab[];
  active: string | null;
  drafts: Record<string, TaskFile>;
}

export type WorkspaceUpdate = (change: (previous: Workspace) => Workspace) => void;

/**
 * Estado de trabalho por tarefa ou projeto (abas do editor, rascunhos, mensagem não enviada), guardado
 * em `av.workspace` para sobreviver a reiniciar o app. Rascunho nunca sai por idade: o LRU descarta
 * primeiro os workspaces sem rascunho, e o que não couber nos limites fica só na memória ("volátil").
 */
export const WORKSPACE_KEY = "av.workspace";
export const WORKSPACE_LIMITS = { items: 40, draftChars: 1_000_000, totalChars: 3_000_000 };
const WRITE_DELAY = 400;

export interface StoredWorkspace extends Workspace {
  touched: number;
}

export interface StoredWorkspaces {
  v: 1;
  items: Record<string, StoredWorkspace>;
}

/** Um rascunho de arquivo, com o workspace (tarefa ou `project:<id>`) a que pertence. */
export interface DraftRef {
  key: string;
  path: string;
  draft: TaskFile;
}

const draftId = (key: string, path: string) => `${key}\n${path}`;
const isRecord = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

function readItem(raw: unknown): StoredWorkspace | null {
  if (!isRecord(raw)) return null;
  // Só caminho e modo voltam do armazenamento: a linha pedida vale para aquela abertura.
  const files = (Array.isArray(raw.files) ? raw.files : [])
    .filter(
      (file): file is FileTab => isRecord(file) && typeof file.path === "string" && (file.mode === "diff" || file.mode === "edit"),
    )
    .map(({ path, mode }) => ({ path, mode }));
  const unique = files.filter((file, index) => files.findIndex((other) => other.path === file.path) === index);
  const drafts: Record<string, TaskFile> = {};
  if (isRecord(raw.drafts)) {
    for (const [path, draft] of Object.entries(raw.drafts)) {
      if (isRecord(draft) && typeof draft.text === "string" && typeof draft.revision === "string") {
        drafts[path] = { text: draft.text, revision: draft.revision };
      }
    }
  }
  const active = typeof raw.active === "string" && unique.some((file) => file.path === raw.active) ? raw.active : null;
  return {
    filesOpen: raw.filesOpen === true,
    message: typeof raw.message === "string" ? raw.message : "",
    tab: typeof raw.tab === "string" ? raw.tab : "changed",
    files: unique,
    active,
    drafts,
    touched: typeof raw.touched === "number" && Number.isFinite(raw.touched) ? raw.touched : 0,
  };
}

/** Confere o que veio do armazenamento: versão, campos e tipos; o que não reconhece fica de fora. */
export function readWorkspaces(raw: unknown): StoredWorkspaces {
  const items: Record<string, StoredWorkspace> = {};
  if (isRecord(raw) && raw.v === 1 && isRecord(raw.items)) {
    for (const [key, value] of Object.entries(raw.items)) {
      const item = readItem(value);
      if (item) items[key] = item;
    }
  }
  return { v: 1, items };
}

/**
 * O que vai para o armazenamento e os rascunhos que ficaram de fora. Os mais recentes têm a vez;
 * workspaces com rascunho nunca saem pelo limite de quantidade.
 */
export function packWorkspaces(
  items: Record<string, StoredWorkspace>,
  limits = WORKSPACE_LIMITS,
): { stored: StoredWorkspaces; volatile: Set<string> } {
  const entries = Object.entries(items).sort(([, a], [, b]) => b.touched - a.touched);
  const volatile = new Set<string>();
  const out: Record<string, StoredWorkspace> = {};
  let kept = 0;
  let budget = limits.totalChars;
  for (const [key, item] of entries) {
    const drafts: Record<string, TaskFile> = {};
    for (const [path, draft] of Object.entries(item.drafts)) {
      if (draft.text.length > limits.draftChars || draft.text.length > budget) {
        volatile.add(draftId(key, path));
        continue;
      }
      budget -= draft.text.length;
      drafts[path] = draft;
    }
    const hasDrafts = Object.keys(drafts).length > 0;
    if (!hasDrafts && kept >= limits.items) continue;
    out[key] = { ...item, drafts };
    kept += 1;
  }
  return { stored: { v: 1, items: out }, volatile };
}

function emptyWorkspace(tab: string): Workspace {
  return { filesOpen: loadUserSettings().openFiles, message: "", tab, files: [], active: null, drafts: {} };
}

export interface WorkspaceStore {
  get: (key: string) => StoredWorkspace | undefined;
  update: (key: string, initial: Workspace, change: (previous: Workspace) => Workspace) => void;
  subscribe: (listener: () => void) => () => void;
  /** Rascunhos que só existem na memória (não couberam ou o armazenamento falhou). */
  volatile: () => ReadonlySet<string>;
  drafts: () => DraftRef[];
  forget: (key: string) => void;
  /** Grava agora o que estava esperando o debounce. */
  flush: () => void;
  dispose: () => void;
}

const stores = new Set<WorkspaceStore>();

export function createWorkspaceStore(): WorkspaceStore {
  let items: Record<string, StoredWorkspace> = {};
  try {
    items = readWorkspaces(JSON.parse(localStorage.getItem(WORKSPACE_KEY) ?? "null")).items;
  } catch {
    items = {};
  }
  let volatile: ReadonlySet<string> = new Set();
  let timer: ReturnType<typeof setTimeout> | null = null;
  const listeners = new Set<() => void>();
  const emit = () => listeners.forEach((listener) => listener());

  const write = () => {
    timer = null;
    const { stored, volatile: left } = packWorkspaces(items);
    try {
      localStorage.setItem(WORKSPACE_KEY, JSON.stringify(stored));
      volatile = left;
    } catch {
      // Cota estourada ou armazenamento indisponível: guarda o resto sem os rascunhos.
      const all = new Set(left);
      for (const [key, item] of Object.entries(stored.items)) {
        for (const path of Object.keys(item.drafts)) all.add(draftId(key, path));
        item.drafts = {};
      }
      try {
        localStorage.setItem(WORKSPACE_KEY, JSON.stringify(stored));
      } catch {
        // Nem assim: tudo fica só nesta visita.
      }
      volatile = all;
    }
    emit();
  };
  const schedule = () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(write, WRITE_DELAY);
  };

  const store: WorkspaceStore = {
    get: (key) => items[key],
    update: (key, initial, change) => {
      const { touched: _, ...previous } = items[key] ?? { ...initial, touched: 0 };
      items = { ...items, [key]: { ...change(previous), touched: Date.now() } };
      emit();
      schedule();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    volatile: () => volatile,
    drafts: () =>
      Object.entries(items).flatMap(([key, item]) =>
        Object.entries(item.drafts).map(([path, draft]) => ({ key, path, draft })),
      ),
    forget: (key) => {
      if (!(key in items)) return;
      const { [key]: _, ...rest } = items;
      items = rest;
      emit();
      schedule();
    },
    flush: () => {
      if (timer) {
        clearTimeout(timer);
        write();
      }
    },
    dispose: () => {
      store.flush();
      stores.delete(store);
    },
  };
  stores.add(store);
  return store;
}

/** A tarefa foi apagada: o workspace dela sai do armazenamento. */
export function forgetWorkspace(key: string) {
  for (const store of stores) store.forget(key);
}

const Context = createContext<WorkspaceStore | null>(null);

export function TaskWorkspaceProvider({ children }: { children: ReactNode }) {
  const [store] = useState(createWorkspaceStore);
  useEffect(() => {
    const flush = () => store.flush();
    window.addEventListener("pagehide", flush);
    return () => {
      window.removeEventListener("pagehide", flush);
      store.dispose();
    };
  }, [store]);
  return <Context.Provider value={store}>{children}</Context.Provider>;
}

export function useWorkspaceStore(): WorkspaceStore {
  const store = useContext(Context);
  if (!store) throw new Error("TaskWorkspaceProvider ausente");
  return store;
}

/** Estado de trabalho (painel de arquivos, rascunhos) guardado por chave. */
export function useWorkspace(key: string, tab: string) {
  const store = useWorkspaceStore();
  const saved = useSyncExternalStore(store.subscribe, () => store.get(key));
  // O painel começa como a configuração manda; depois vale o que o usuário fez nesta tarefa.
  const initial: Workspace = saved ?? emptyWorkspace(tab);
  const update: WorkspaceUpdate = (change) => store.update(key, initial, change);
  return { workspace: initial, update };
}

/** O rascunho deste arquivo não coube no armazenamento: some se o app fechar. */
export function useDraftVolatile(key: string, path: string): boolean {
  const store = useWorkspaceStore();
  return useSyncExternalStore(store.subscribe, () => store.volatile().has(draftId(key, path)));
}

export function isDraftVolatile(store: WorkspaceStore, ref: Pick<DraftRef, "key" | "path">) {
  return store.volatile().has(draftId(ref.key, ref.path));
}

export function useTaskWorkspace(task: Task) {
  return useWorkspace(task.id, task.worktree ? "changed" : "all");
}

export const projectWorkspaceKey = (projectId: string) => `project:${projectId}`;

/** Sessões locais compartilham os arquivos do projeto, então o rascunho é do projeto. */
export function useProjectWorkspace(projectId: string) {
  return useWorkspace(projectWorkspaceKey(projectId), "changed");
}

/** Abre (ou foca) a aba de um arquivo no modo pedido; com `line`, o editor vai até ela. */
export function openFile(state: Workspace, path: string, mode: FileMode, line?: number): Workspace {
  const tab: FileTab = line && line > 0 ? { path, mode, goto: { line, at: Date.now() } } : { path, mode };
  const files = state.files.some((file) => file.path === path)
    ? state.files.map((file) => (file.path === path ? tab : file))
    : [...state.files, tab];
  return { ...state, files, active: path };
}

/** Abre um arquivo do projeto no editor da visão do projeto (`project:<id>`), na linha pedida. */
export function openProjectFile(store: WorkspaceStore, projectId: string, path: string, line?: number) {
  store.update(projectWorkspaceKey(projectId), emptyWorkspace("changed"), (state) => openFile(state, path, "edit", line));
}

/** Fecha a aba e descarta o rascunho dela; o foco vai para a vizinha. */
export function closeFile(state: Workspace, path: string): Workspace {
  const index = state.files.findIndex((file) => file.path === path);
  if (index < 0) return state;
  const files = state.files.filter((file) => file.path !== path);
  const drafts = { ...state.drafts };
  delete drafts[path];
  const active = state.active === path ? (files[Math.min(index, files.length - 1)]?.path ?? null) : state.active;
  return { ...state, files, active, drafts };
}
