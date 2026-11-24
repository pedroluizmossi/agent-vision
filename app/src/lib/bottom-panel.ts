import { useSyncExternalStore } from "react";

/**
 * Painel inferior solto: abas de terminal (shell ou TUI de agent, processos do daemon) e de chat
 * (tarefas com `chat: true`). Aqui fica só o que está aberto na tela, em `av.layout.panel`; os
 * terminais e as conversas continuam no daemon quando a aba fecha.
 */
export type PanelTab =
  | { id: string; kind: "terminal"; terminalId: string }
  /** `taskId` vazio: chat novo, ainda escolhendo agent e pasta. */
  | { id: string; kind: "chat"; taskId: string | null };

export interface PanelState {
  open: boolean;
  /** Ocupa a área toda abaixo do cabeçalho (lateral e tela atual ficam por baixo). */
  maximized: boolean;
  tabs: PanelTab[];
  active: string | null;
}

const KEY = "av.layout.panel";
const EMPTY: PanelState = { open: false, maximized: false, tabs: [], active: null };

export function readPanel(raw: unknown): PanelState {
  if (!raw || typeof raw !== "object") return EMPTY;
  const value = raw as Partial<PanelState>;
  const tabs = (Array.isArray(value.tabs) ? value.tabs : []).filter(
    (tab): tab is PanelTab =>
      !!tab && typeof tab.id === "string" &&
      ((tab.kind === "terminal" && typeof tab.terminalId === "string") ||
        (tab.kind === "chat" && (tab.taskId === null || typeof tab.taskId === "string"))),
  );
  const active = tabs.some((tab) => tab.id === value.active) ? value.active! : (tabs.at(-1)?.id ?? null);
  return { open: value.open === true, maximized: value.maximized === true, tabs, active };
}

function load(): PanelState {
  try {
    return readPanel(JSON.parse(localStorage.getItem(KEY) ?? "null"));
  } catch {
    return EMPTY;
  }
}

let state: PanelState = load();
const listeners = new Set<() => void>();

function set(next: PanelState) {
  state = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Armazenamento indisponível: o painel vale só nesta visita.
  }
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export function usePanel(): PanelState {
  return useSyncExternalStore(subscribe, () => state);
}

type NewTab = PanelTab extends infer T ? (T extends PanelTab ? Omit<T, "id"> : never) : never;

let counter = 0;
const newId = () => `${Date.now().toString(36)}-${(counter++).toString(36)}`;

/** Abre a aba (ou a que já mostra o mesmo terminal ou chat) e mostra o painel. */
function show(tab: NewTab) {
  const same = state.tabs.find(
    (t) =>
      (t.kind === "terminal" && tab.kind === "terminal" && t.terminalId === tab.terminalId) ||
      // Um chat novo ainda sem mensagem também é reaproveitado.
      (t.kind === "chat" && tab.kind === "chat" && t.taskId === tab.taskId),
  );
  if (same) return set({ ...state, open: true, active: same.id });
  const added = { ...tab, id: newId() } as PanelTab;
  set({ ...state, open: true, tabs: [...state.tabs, added], active: added.id });
}

export const panel = {
  toggle: () => set({ ...state, open: !state.open }),
  /** Esconder sempre volta ao painel embaixo para a próxima vez. */
  setOpen: (open: boolean) => set({ ...state, open, maximized: open && state.maximized }),
  /** O botão do cabeçalho: abre em tela cheia, ou fecha se já estiver assim. */
  toggleFullscreen: () =>
    set(state.open && state.maximized ? { ...state, open: false, maximized: false } : { ...state, open: true, maximized: true }),
  setMaximized: (maximized: boolean) => set({ ...state, open: true, maximized }),
  select: (id: string) => set({ ...state, active: id }),
  openTerminal: (terminalId: string) => show({ kind: "terminal", terminalId }),
  newChat: () => show({ kind: "chat", taskId: null }),
  openChat: (taskId: string) => show({ kind: "chat", taskId }),
  /** O chat novo da aba `id` foi enviado e virou a tarefa `taskId`. */
  bindChat: (id: string, taskId: string) =>
    set({ ...state, tabs: state.tabs.map((t) => (t.id === id && t.kind === "chat" ? { ...t, taskId } : t)) }),
  close: (id: string) => {
    const i = state.tabs.findIndex((t) => t.id === id);
    if (i === -1) return;
    const tabs = state.tabs.filter((t) => t.id !== id);
    const active = state.active === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? null) : state.active;
    const open = tabs.length > 0 && state.open;
    set({ open, maximized: open && state.maximized, tabs, active });
  },
  /** Só para os testes: volta ao que está gravado. */
  reload: () => set(load()),
};
