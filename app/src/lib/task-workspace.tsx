import { createContext, useContext, useEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from "react";
import type { Task } from "@/api";
import { zoomBy } from "@/lib/file-zoom";
import { splitScreen } from "@/lib/screen-line";
import { loadUserSettings } from "@/lib/user-settings";

export type FileMode = "diff" | "view";

export interface FileTab {
  path: string;
  mode: FileMode;
  /** Linha a mostrar ao abrir (link de stack trace); `at` muda a cada pedido, para repetir a mesma linha. */
  goto?: { line: number; at: number };
  /** Markdown formatado ou o código dele; sem escolha, vale a preferência. */
  preview?: boolean;
  /** Tamanho do texto deste arquivo, em porcentagem do normal. */
  zoom?: number;
}

/**
 * A linha da tela atual de uma mensagem que voltou ao campo: não aparece ali e vai de novo no reenvio. `left`: o texto que saiu do
 * campo com ela, para ela seguir só com ele.
 */
interface HeldScreen {
  line: string;
  left?: string;
}

export interface Workspace {
  filesOpen: boolean;
  message: string;
  screen?: HeldScreen;
  tab: string;
  /** Arquivos abertos no editor, na ordem das abas. */
  files: FileTab[];
  active: string | null;
}

export type WorkspaceUpdate = (change: (previous: Workspace) => Workspace) => void;

export const WORKSPACE_KEY = "av.workspace";
/** O foco está num arquivo aberto (`data-scope`), para os atalhos do editor. */
export const FILES_SCOPE = "files";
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
  // Só caminho, modo, a escolha do Markdown e o tamanho voltam do armazenamento: a linha pedida vale para aquela abertura.
  const files = (Array.isArray(raw.files) ? raw.files : [])
    .filter(
      (file): file is FileTab => isRecord(file) && typeof file.path === "string" && (file.mode === "diff" || file.mode === "view"),
    )
    .map(({ path, mode, preview, zoom }) => ({
      path, mode, ...(typeof preview === "boolean" && { preview }), ...(typeof zoom === "number" && Number.isFinite(zoom) && { zoom: zoomBy(zoom) }),
    }));
  const screen = isRecord(raw.screen) && typeof raw.screen.line === "string"
    ? { line: raw.screen.line, ...(typeof raw.screen.left === "string" && { left: raw.screen.left }) } : undefined;
  const unique = files.filter((file, index) => files.findIndex((other) => other.path === file.path) === index);
  const active = typeof raw.active === "string" && unique.some((file) => file.path === raw.active) ? raw.active : null;
  return {
    filesOpen: raw.filesOpen === true,
    message: typeof raw.message === "string" ? raw.message : "",
    ...(screen && { screen }),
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
  const setText = (message: string) => update((state) => writeDraft(state, message));
  return { text, setText };
}

/** O campo muda. Vazio, ele diz com que texto a linha guardada saiu; outra mensagem começada do zero não a leva. */
function writeDraft(state: Workspace, message: string): Workspace {
  const { screen, ...rest } = state;
  if (!screen) return { ...rest, message };
  const before = state.message.trim();
  if (!message.trim()) return { ...rest, message, screen: before ? { line: screen.line, left: before } : screen };
  if (!before && screen.left !== undefined && !message.includes(screen.left)) return { ...rest, message };
  return { ...rest, message, screen: { line: screen.line } };
}

/** Uma mensagem enviada volta ao campo, antes ou depois do que já estava escrito nele: só o texto, com a linha da tela guardada. */
export function returnToDraft(state: Workspace, sent: string, place: "before" | "after"): Workspace {
  const { text, screen } = splitScreen(sent);
  const current = state.message.trim();
  const message = (place === "before" ? [text, current] : [current, text]).filter(Boolean).join("\n\n");
  return { ...state, message, ...(screen && { screen: { line: screen.line } }) };
}

/** A linha da tela que o texto enviado leva: `take` a tira do rascunho e `keep` a devolve se o envio não deu certo. */
export function useHeldScreen(task: Task) {
  const { read, update } = useWorkspaceAccess(task.id, taskTab(task));
  return {
    take: (text: string): string | null => {
      const { message, screen } = read();
      if (!screen?.left || message.trim() || (text !== screen.left && !text.startsWith(`${screen.left}\n\n`))) return null;
      update(({ screen: _, ...state }) => state);
      return screen.line;
    },
    keep: (line: string, left: string) => update((state) => ({ ...state, screen: { line, left } })),
  };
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

/**
 * O editor do centro: os arquivos que uma janela lateral abriu, ao lado de qualquer tela. Um projeto por vez, e as abas de cada um
 * ficam guardadas para quando ele voltar.
 */
const centerKey = (projectId: string) => `editor:${projectId}`;
let centerProject: string | null = null;
const centerListeners = new Set<() => void>();
const subscribeCenter = (listener: () => void) => {
  centerListeners.add(listener);
  return () => void centerListeners.delete(listener);
};

export const useCenterProject = () => useSyncExternalStore(subscribeCenter, () => centerProject);

export function useCenterWorkspace(projectId: string) {
  return useWorkspace(centerKey(projectId), "all");
}

export function openCenterFile(store: WorkspaceStore, projectId: string, path: string, mode: FileMode, line?: number) {
  openWorkspaceFile(store, centerKey(projectId), path, mode, line);
  centerProject = projectId;
  centerListeners.forEach((listener) => listener());
}

/** Abre (ou foca) a aba de um arquivo no modo pedido; com `line`, o editor vai até ela. */
export function openFile(state: Workspace, path: string, mode: FileMode, line?: number): Workspace {
  const tab: FileTab = line && line > 0 ? { path, mode, goto: { line, at: Date.now() } } : { path, mode };
  const files = state.files.some((file) => file.path === path)
    // A linha pedida é do código: a escolha de ver o Markdown formatado não vale para ela.
    ? state.files.map((file) => (file.path === path ? { ...tab, ...(file.zoom && { zoom: file.zoom }), ...(!tab.goto && file.preview !== undefined && { preview: file.preview }) } : file))
    : [...state.files, tab];
  return { ...state, files, active: path };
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
