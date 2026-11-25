import { useSyncExternalStore } from "react";

/**
 * Estado da lateral que sobrevive a reabrir o app (`av.sidebar` no localStorage).
 * Só preferências de interface: nada de tarefas ou histórico.
 */
export type SidebarState = {
  /** Projeto (chave do grupo) → expandido. Sem entrada, vale o padrão da lateral. */
  open: Record<string, boolean>;
  /** `<grupo>:tasks` ou `<grupo>:sessions` → recolhida. */
  collapsed: Record<string, boolean>;
  /** Filtro de agent das sessões locais. */
  agent: string;
  /** Mostra só as tarefas fixadas (combina com o filtro de estado da URL). */
  pinnedOnly: boolean;
  /** Etiqueta escolhida no filtro das tarefas; `null` mostra todas. */
  label: string | null;
  /** Tarefa principal → subtarefas abertas na lista. Só guarda as abertas: fechada é o padrão. */
  subtasks: Record<string, boolean>;
  /** Última tela aberta (caminho + busca do router), para reabrir onde parou. */
  last: string | null;
};

const KEY = "av.sidebar";
const DEFAULT: SidebarState = { open: {}, collapsed: {}, agent: "all", pinnedOnly: false, label: null, subtasks: {}, last: null };

function record(value: unknown): Record<string, boolean> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  return Object.fromEntries(Object.entries(value).filter(([, v]) => typeof v === "boolean"));
}

function load(): SidebarState {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (!saved || typeof saved !== "object") return DEFAULT;
    return {
      open: record(saved.open),
      collapsed: record(saved.collapsed),
      agent: typeof saved.agent === "string" ? saved.agent : DEFAULT.agent,
      pinnedOnly: saved.pinnedOnly === true,
      label: typeof saved.label === "string" && saved.label.trim() ? saved.label : null,
      subtasks: record(saved.subtasks),
      last: typeof saved.last === "string" && saved.last.startsWith("/") ? saved.last : null,
    };
  } catch {
    return DEFAULT;
  }
}

let state: SidebarState | undefined;
const listeners = new Set<() => void>();

function current() {
  return (state ??= load());
}

export function updateSidebarState(change: (state: SidebarState) => SidebarState) {
  const next = change(current());
  if (next === state) return;
  state = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Armazenamento indisponível (janela privada): segue só em memória.
  }
  listeners.forEach((listener) => listener());
}

/** Relê do armazenamento; usado nos testes. */
export function resetSidebarState() {
  state = undefined;
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useSidebarState<T>(select: (state: SidebarState) => T): T {
  return useSyncExternalStore(subscribe, () => select(current()));
}

export function getSidebarState() {
  return current();
}

export function setGroupOpen(key: string, open: boolean) {
  updateSidebarState((s) => (s.open[key] === open ? s : { ...s, open: { ...s.open, [key]: open } }));
}

export function setSectionCollapsed(key: string, collapsed: boolean) {
  updateSidebarState((s) => {
    if (!!s.collapsed[key] === collapsed) return s;
    const { [key]: _, ...rest } = s.collapsed;
    // Só guarda as recolhidas: aberta é o padrão.
    return { ...s, collapsed: collapsed ? { ...rest, [key]: true } : rest };
  });
}

export function setSubtasksOpen(taskId: string, open: boolean) {
  updateSidebarState((s) => {
    if (!!s.subtasks[taskId] === open) return s;
    const { [taskId]: _, ...rest } = s.subtasks;
    return { ...s, subtasks: open ? { ...rest, [taskId]: true } : rest };
  });
}

export function setSessionAgent(agent: string) {
  updateSidebarState((s) => (s.agent === agent ? s : { ...s, agent }));
}

export function setTaskPinnedOnly(pinnedOnly: boolean) {
  updateSidebarState((s) => (s.pinnedOnly === pinnedOnly ? s : { ...s, pinnedOnly }));
}

export function setTaskLabel(label: string | null) {
  updateSidebarState((s) => (s.label === label ? s : { ...s, label }));
}

export function setLastLocation(last: string) {
  updateSidebarState((s) => (s.last === last ? s : { ...s, last }));
}
