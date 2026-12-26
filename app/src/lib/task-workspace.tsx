import { createContext, useContext, useEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from "react";
import type { Task } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";

export type FileMode = "diff" | "view";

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
}

export type WorkspaceUpdate = (change: (previous: Workspace) => Workspace) => void;

export const WORKSPACE_KEY = "av.workspace";
const WRITE_DELAY = 400;

export interface StoredWorkspace extends Workspace {
  touched: number;
}

export interface StoredWorkspaces {
  v: 1;
  items: Record<string, StoredWorkspace>;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

function readItem(raw: unknown): StoredWorkspace | null {
  if (!isRecord(raw)) return null;
  // Só caminho e modo voltam do armazenamento: a linha pedida vale para aquela abertura.
  const files = (Array.isArray(raw.files) ? raw.files : [])
    .filter(
      (file): file is FileTab => isRecord(file) && typeof file.path === "string" && (file.mode === "diff" || file.mode === "view"),
    )
    .map(({ path, mode }) => ({ path, mode }));
  const unique = files.filter((file, index) => files.findIndex((other) => other.path === file.path) === index);
  const active = typeof raw.active === "string" && unique.some((file) => file.path === raw.active) ? raw.active : null;
  return {
    filesOpen: raw.filesOpen === true,
    message: typeof raw.message === "string" ? raw.message : "",
    tab: typeof raw.tab === "string" ? raw.tab : "changed",
    files: unique,
    active,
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

const EMPTY_FILES: FileTab[] = [];

function emptyWorkspace(tab: string): Workspace {
  return { filesOpen: loadUserSettings().openFiles, message: "", tab, files: EMPTY_FILES, active: null };
}

export interface WorkspaceStore {
  get: (key: string) => StoredWorkspace | undefined;
  update: (key: string, initial: Workspace, change: (previous: Workspace) => Workspace) => void;
  subscribe: (listener: () => void) => () => void;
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
  let timer: ReturnType<typeof setTimeout> | null = null;
  const listeners = new Set<() => void>();
  const emit = () => listeners.forEach((listener) => listener());

  const write = () => {
    timer = null;
    const recent = Object.entries(items).sort(([, a], [, b]) => b.touched - a.touched).slice(0, 40);
    const stored: StoredWorkspaces = { v: 1, items: Object.fromEntries(recent) };
    try {
      localStorage.setItem(WORKSPACE_KEY, JSON.stringify(stored));
    } catch {
      // Sem espaço, as abas e a mensagem ficam apenas na memória.
    }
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

function useWorkspaceAccess(key: string, tab: string) {
  const store = useWorkspaceStore();
  const initial = useMemo(() => emptyWorkspace(tab), [key, tab]);
  const read = () => store.get(key) ?? initial;
  const update: WorkspaceUpdate = (change) => store.update(key, initial, change);
  return { subscribe: store.subscribe, read, update };
}

/** O painel acompanha só os arquivos. Digitar no rascunho não deve redesenhar a conversa. */
function useWorkspace(key: string, tab: string) {
  const { subscribe, read, update } = useWorkspaceAccess(key, tab);
  const filesOpen = useSyncExternalStore(subscribe, () => read().filesOpen);
  const files = useSyncExternalStore(subscribe, () => read().files);
  const active = useSyncExternalStore(subscribe, () => read().active);
  const selected = useSyncExternalStore(subscribe, () => read().tab);
  return { workspace: { filesOpen, files, active, tab: selected }, update };
}

const taskTab = (task: Task) => task.worktree ? "changed" : "all";

export function useTaskWorkspace(task: Task) {
  return useWorkspace(task.id, taskTab(task));
}

export function useTaskWorkspaceUpdate(task: Task) {
  return useWorkspaceAccess(task.id, taskTab(task)).update;
}

export function useTaskDraft(task: Task) {
  const { subscribe, read, update } = useWorkspaceAccess(task.id, taskTab(task));
  const text = useSyncExternalStore(subscribe, () => read().message);
  const setText = (message: string) => update((state) => ({ ...state, message }));
  return { text, setText };
}

/** A resposta que está sendo escrita na tela de uma sessão local: fica com ela até virar a primeira mensagem do chat. */
export function useSessionDraft(agent: string, sessionId: string) {
  const store = useWorkspaceStore();
  const key = `session:${agent}:${sessionId}`;
  const { subscribe, read, update } = useWorkspaceAccess(key, "all");
  const text = useSyncExternalStore(subscribe, () => read().message);
  return {
    text,
    setText: (message: string) => update((state) => ({ ...state, message })),
    forget: () => store.forget(key),
  };
}

export function useSessionDraftUpdate(agent: string, sessionId: string) {
  return useWorkspaceAccess(`session:${agent}:${sessionId}`, "all").update;
}

export const projectWorkspaceKey = (projectId: string) => `project:${projectId}`;

/** Sessões locais compartilham os abas de arquivos do projeto. */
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
  openWorkspaceFile(store, projectWorkspaceKey(projectId), path, "view", line);
}

export function openWorkspaceFile(store: WorkspaceStore, key: string, path: string, mode: FileMode, line?: number) {
  store.update(key, emptyWorkspace("changed"), (state) => openFile(state, path, mode, line));
}

/** Ao fechar a aba, o foco vai para a vizinha. */
export function closeFile(state: Workspace, path: string): Workspace {
  const index = state.files.findIndex((file) => file.path === path);
  if (index < 0) return state;
  const files = state.files.filter((file) => file.path !== path);
  const active = state.active === path ? (files[Math.min(index, files.length - 1)]?.path ?? null) : state.active;
  return { ...state, files, active };
}
