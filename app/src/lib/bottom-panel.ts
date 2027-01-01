import { useSyncExternalStore } from "react";
import { clearDraft, panelDraftScope } from "@/lib/drafts";
import { toolWindows, useLayout } from "@/lib/tool-windows";

/**
 * Painel de chats e terminais (a tool window `console`): abas de terminal (shell ou TUI de agent,
 * processos do daemon) e de chat (tarefas com `chat: true`). Aqui ficam só as abas abertas, em
 * `av.layout.panel`; aberto, posição e tela cheia são do gerenciador de janelas. Os terminais e as
 * conversas continuam no daemon quando a aba fecha.
 */
export type PanelTab =
  | { id: string; kind: "terminal"; terminalId: string }
  /** `taskId` vazio: chat novo, ainda escolhendo agent e pasta. */
  | { id: string; kind: "chat"; taskId: string | null };

interface Tabs {
  tabs: PanelTab[];
  active: string | null;
}

export interface PanelState extends Tabs {
  open: boolean;
  /** Ocupa a área toda da tela atual (que continua montada, escondida). */
  maximized: boolean;
}

export const CONSOLE = "console";
const KEY = "av.layout.panel";
const EMPTY: Tabs = { tabs: [], active: null };

export function readPanel(raw: unknown): Tabs {
  if (!raw || typeof raw !== "object") return EMPTY;
  const value = raw as Partial<Tabs>;
  const tabs = (Array.isArray(value.tabs) ? value.tabs : []).filter(
    (tab): tab is PanelTab =>
      !!tab && typeof tab.id === "string" &&
      ((tab.kind === "terminal" && typeof tab.terminalId === "string") ||
        (tab.kind === "chat" && (tab.taskId === null || typeof tab.taskId === "string"))),
  );
  const active = tabs.some((tab) => tab.id === value.active) ? value.active! : (tabs.at(-1)?.id ?? null);
  return { tabs, active };
}

function load(): Tabs {
  try {
    return readPanel(JSON.parse(localStorage.getItem(KEY) ?? "null"));
  } catch {
    return EMPTY;
  }
}

let state: Tabs | null = null;
const listeners = new Set<() => void>();
const current = () => (state ??= load());

function set(next: Tabs) {
  state = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Armazenamento indisponível: as abas valem só nesta visita.
  }
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export function usePanel(): PanelState {
  const tabs = useSyncExternalStore(subscribe, current);
  const layout = useLayout();
  const open = Object.values(layout.visible).includes(CONSOLE) || layout.floating.includes(CONSOLE);
  return { ...tabs, open, maximized: open && layout.maximized === CONSOLE };
}

type NewTab = PanelTab extends infer T ? (T extends PanelTab ? Omit<T, "id"> : never) : never;

let counter = 0;
const newId = () => `${Date.now().toString(36)}-${(counter++).toString(36)}`;

const isOpen = () => {
  const layout = toolWindows.get();
  return Object.values(layout.visible).includes(CONSOLE) || layout.floating.includes(CONSOLE);
};

/** Abre a aba (ou a que já mostra o mesmo terminal ou chat) e mostra o painel. */
function show(tab: NewTab) {
  const { tabs } = current();
  const same = tabs.find(
    (t) =>
      (t.kind === "terminal" && tab.kind === "terminal" && t.terminalId === tab.terminalId) ||
      // Um chat novo ainda sem mensagem também é reaproveitado.
      (t.kind === "chat" && tab.kind === "chat" && t.taskId === tab.taskId),
  );
  if (same) set({ tabs, active: same.id });
  else {
    const added = { ...tab, id: newId() } as PanelTab;
    set({ tabs: [...tabs, added], active: added.id });
  }
  toolWindows.show(CONSOLE);
}

export const panel = {
  toggle: () => toolWindows.toggle(CONSOLE, { focus: true }),
  isOpen,
  /** Esconder sempre volta ao painel encaixado para a próxima vez. */
  setOpen: (open: boolean) => (open ? toolWindows.show(CONSOLE) : toolWindows.hide(CONSOLE)),
  /** O botão do cabeçalho: abre em tela cheia, ou fecha se já estiver assim. */
  toggleFullscreen: () => {
    const layout = toolWindows.get();
    if (isOpen() && layout.maximized === CONSOLE) toolWindows.hide(CONSOLE);
    else toolWindows.setMaximized(CONSOLE, true);
  },
  setMaximized: (maximized: boolean) => toolWindows.setMaximized(CONSOLE, maximized),
  select: (id: string) => set({ ...current(), active: id }),
  /** O terminal da aba ativa, mesmo com o painel escondido. */
  activeTerminal: () => {
    const { tabs, active } = current();
    const tab = tabs.find((t) => t.id === active);
    return tab?.kind === "terminal" ? tab.terminalId : null;
  },
  openTerminal: (terminalId: string) => show({ kind: "terminal", terminalId }),
  newChat: () => show({ kind: "chat", taskId: null }),
  openChat: (taskId: string) => show({ kind: "chat", taskId }),
  /** O chat novo da aba `id` foi enviado e virou a tarefa `taskId`. */
  bindChat: (id: string, taskId: string) => {
    const { tabs, active } = current();
    set({ active, tabs: tabs.map((t) => (t.id === id && t.kind === "chat" ? { ...t, taskId } : t)) });
  },
  close: (id: string) => {
    const { tabs: before, active: was } = current();
    const i = before.findIndex((t) => t.id === id);
    if (i === -1) return;
    const tabs = before.filter((t) => t.id !== id);
    const active = was === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? null) : was;
    clearDraft(panelDraftScope(id));
    set({ tabs, active });
    if (tabs.length === 0) toolWindows.hide(CONSOLE);
  },
  /** Só para os testes: volta ao que está gravado. */
  reload: () => {
    state = null;
    toolWindows.reload();
    for (const listener of listeners) listener();
  },
};
