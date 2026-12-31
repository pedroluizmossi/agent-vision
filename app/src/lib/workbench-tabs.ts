import { useSyncExternalStore } from "react";

/**
 * Abas da área central do workbench (`av.workbenchTabs` no localStorage).
 * Guarda só as rotas abertas e quais estão fixadas — nunca dados de tarefas, projetos ou histórico.
 */
export interface WorkbenchTab {
  /** Caminho da tela atual sem busca nem fragmento, usado também no painel dividido. */
  key: string;
  /** Destino completo do router (caminho + busca), atualizado quando os parâmetros mudam. */
  href: string;
  /** Abas fixadas ficam agrupadas à esquerda e não fecham em "Fechar outras" / "Fechar todas". */
  pinned?: boolean;
}

export interface WorkbenchTabsState {
  tabs: readonly WorkbenchTab[];
  activeKey: string | null;
  /** Aba aberta lado a lado no painel dividido do workbench (`null` quando sem divisão). */
  splitKey: string | null;
  /** Pilha em memória das últimas abas fechadas, para "Reabrir aba fechada". */
  closed: readonly WorkbenchTab[];
}

const KEY = "av.workbenchTabs";
const MAX_TABS = 30;
const MAX_CLOSED = 10;

const EMPTY: WorkbenchTabsState = { tabs: [], activeKey: null, splitKey: null, closed: [] };

/** Telas principais que já têm botão fixo no cabeçalho e não viram abas. */
const PRIMARY_NAV_KEYS = new Set([
  "/",
  "/chat",
  "/orchestration",
  "/board",
  "/live",
  "/bots",
  "/agents",
  "/links",
  "/schedules",
  "/workflows",
  "/store",
  "/usage",
]);

export function isPrimaryNavKey(key: string): boolean {
  return PRIMARY_NAV_KEYS.has(key) || key.startsWith("/plugins/");
}

/** O painel dividido sabe mostrar conversas, projetos, quadros e sessões locais; o resto (terminais, plugins) não. */
export function canSplit(key: string): boolean {
  return /^\/(?:tasks|chat|projects|board)\/[^/]+$|^\/sessions\/[^/]+\/[^/]+$/.test(key);
}

/** Chave estável de uma rota para deduplicação de abas (caminho normalizado, sem query/hash). */
export function tabKeyOf(href: string): string {
  const path = (href.split(/[?#]/)[0] || "/").replace(/\/+$/, "");
  return path.startsWith("/") ? (path || "/") : `/${path}`;
}

/** Chat e detalhe são duas telas da mesma tarefa. A última rota visitada define a tela da aba. */
function identity(key: string): string {
  return key.replace(/^\/chat\/([^/]+)$/, "/tasks/$1");
}

/** Terminais vivem na memória do daemon e podem não existir mais ao reabrir o app. */
function isEphemeral(key: string): boolean {
  return key.startsWith("/terminals/");
}

function normalizeHref(href: string): string {
  const trimmed = href.trim();
  if (!trimmed) return "/";
  return trimmed.startsWith("/") ? trimmed : `/${trimmed}`;
}

function sortPinnedFirst(tabs: WorkbenchTab[]): WorkbenchTab[] {
  const pinned = tabs.filter((t) => t.pinned);
  const regular = tabs.filter((t) => !t.pinned);
  return [...pinned, ...regular];
}

/** No teto, sai a aba não fixada mais antiga que não está em `keep` (a que abre agora e a do painel dividido). */
function withinLimit(tabs: WorkbenchTab[], ...keep: (string | null)[]): WorkbenchTab[] {
  if (tabs.length <= MAX_TABS) return tabs;
  const oldest = tabs.findIndex((t) => !t.pinned && !keep.includes(t.key));
  return oldest === -1 ? tabs : tabs.filter((_, i) => i !== oldest);
}

function readTabs(raw: unknown, active: string | null): WorkbenchTab[] {
  if (!Array.isArray(raw)) return [];
  const out: WorkbenchTab[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const href = typeof (item as { href?: unknown }).href === "string" ? normalizeHref((item as { href: string }).href) : null;
    if (!href) continue;
    const key = tabKeyOf(href);
    if (isEphemeral(key) || isPrimaryNavKey(key)) continue;
    const pinned = (item as { pinned?: unknown }).pinned === true;
    const existing = out.find((tab) => identity(tab.key) === identity(key));
    if (existing) {
      if (pinned) existing.pinned = true;
      if (key === active) Object.assign(existing, { key, href });
      continue;
    }
    out.push(pinned ? { key, href, pinned: true } : { key, href });
    if (out.length >= MAX_TABS) break;
  }
  return sortPinnedFirst(out);
}

function load(): WorkbenchTabsState {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (!saved || typeof saved !== "object") return EMPTY;
    const savedActive = typeof (saved as { activeKey?: unknown }).activeKey === "string"
      ? (saved as { activeKey: string }).activeKey
      : null;
    const tabs = readTabs(saved.tabs, savedActive);
    const activeKey = savedActive && tabs.some((t) => t.key === savedActive)
      ? savedActive
      : (tabs[0]?.key ?? null);
    const savedSplit = typeof (saved as { splitKey?: unknown }).splitKey === "string"
      ? (saved as { splitKey: string }).splitKey
      : null;
    const splitKey = savedSplit && savedSplit !== activeKey && tabs.some((t) => t.key === savedSplit)
      ? savedSplit
      : null;
    return { tabs, activeKey, splitKey, closed: [] };
  } catch {
    return EMPTY;
  }
}

function persist(next: WorkbenchTabsState) {
  try {
    const tabs = next.tabs.filter((t) => !isEphemeral(t.key)).slice(0, MAX_TABS);
    const activeKey = next.activeKey && tabs.some((t) => t.key === next.activeKey)
      ? next.activeKey
      : (tabs[0]?.key ?? null);
    const splitKey = next.splitKey && next.splitKey !== activeKey && tabs.some((t) => t.key === next.splitKey)
      ? next.splitKey
      : null;
    localStorage.setItem(KEY, JSON.stringify({ tabs, activeKey, splitKey }));
  } catch {
    // Armazenamento indisponível (janela privada): segue só em memória.
  }
}

let state: WorkbenchTabsState | undefined;
const listeners = new Set<() => void>();

function current(): WorkbenchTabsState {
  return (state ??= load());
}

function commit(next: WorkbenchTabsState) {
  if (next === state) return;
  state = next;
  persist(next);
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function pushClosed(closed: readonly WorkbenchTab[], removed: WorkbenchTab[]): WorkbenchTab[] {
  const keep = removed.filter((t) => !isEphemeral(t.key));
  if (keep.length === 0) return [...closed];
  const keys = new Set(keep.map((t) => identity(t.key)));
  return [...closed.filter((t) => !keys.has(identity(t.key))), ...keep].slice(-MAX_CLOSED);
}

function neighborHref(tabs: readonly WorkbenchTab[], removedIndex: number): string {
  if (tabs.length === 0) return "/";
  const next = tabs[Math.min(removedIndex, tabs.length - 1)];
  return next?.href ?? "/";
}

/** A vizinha com quem `key` troca de lugar ao andar `delta`, ou `null` na ponta do grupo dela. */
export function shiftTarget(tabs: readonly WorkbenchTab[], key: string, delta: 1 | -1): string | null {
  const index = tabs.findIndex((t) => t.key === key);
  const next = index === -1 ? undefined : tabs[index + delta];
  return next && Boolean(next.pinned) === Boolean(tabs[index]!.pinned) ? next.key : null;
}

export const workbenchTabs = {
  get(): WorkbenchTabsState {
    return current();
  },

  /** Sincroniza a barra com a rota atual do router: ativa a aba existente ou abre uma nova (só para itens). */
  syncRoute(rawHref: string) {
    const href = normalizeHref(rawHref);
    const key = tabKeyOf(href);
    const s = current();
    if (isPrimaryNavKey(key)) {
      if (s.activeKey === null) return;
      commit({ ...s, activeKey: null });
      return;
    }
    const index = s.tabs.findIndex((t) => identity(t.key) === identity(key));
    if (index !== -1) {
      const existing = s.tabs[index]!;
      const nextSplit = s.splitKey === existing.key ? null : s.splitKey;
      if (s.activeKey === key && existing.href === href && s.splitKey === nextSplit) return;
      const tabs = existing.href === href
        ? s.tabs
        : s.tabs.map((t, i) => (i === index ? { ...t, key, href } : t));
      commit({ ...s, tabs, activeKey: key, splitKey: nextSplit });
      return;
    }
    commit({ ...s, tabs: withinLimit([...s.tabs, { key, href }], key, s.splitKey), activeKey: key });
  },

  /** A tela da aba ativa virou outra (a sessão que passou a ser um chat): a aba segue com o endereço novo, no lugar dela. */
  replaceActive(from: string, rawHref: string) {
    const href = normalizeHref(rawHref);
    const key = tabKeyOf(href);
    const s = current();
    if (s.activeKey !== from || s.tabs.some((t) => identity(t.key) === identity(key))) return;
    commit({ ...s, tabs: s.tabs.map((t) => (t.key === from ? { ...t, key, href } : t)), activeKey: key });
  },

  /**
   * Fecha uma aba. Devolve o `href` para onde navegar se a aba fechada era a ativa (ou `null`
   * se a aba ativa não mudou). Abas fixadas ignoram fechamento acidental a menos que `force` seja `true`.
   */
  close(key: string, options?: { force?: boolean }): string | null {
    const s = current();
    const index = s.tabs.findIndex((t) => t.key === key);
    if (index === -1) return null;
    const target = s.tabs[index]!;
    if (target.pinned && !options?.force) return null;
    const remaining = s.tabs.filter((t) => t.key !== key);
    const closed = pushClosed(s.closed, [target]);
    if (remaining.length === 0) {
      commit({ tabs: [], activeKey: null, splitKey: null, closed });
      return s.activeKey === key ? "/" : null;
    }
    const splitKey = s.splitKey && s.splitKey !== key && remaining.some((t) => t.key === s.splitKey) ? s.splitKey : null;
    if (s.activeKey !== key) {
      commit({ ...s, tabs: remaining, splitKey, closed });
      return null;
    }
    const nextHref = neighborHref(remaining, index);
    const nextActive = tabKeyOf(nextHref);
    commit({ tabs: remaining, activeKey: nextActive, splitKey: splitKey === nextActive ? null : splitKey, closed });
    return nextHref;
  },

  /** Fecha todas as abas não fixadas exceto `key`. Devolve o `href` de destino se a ativa fechou. */
  closeOthers(key: string): string | null {
    const s = current();
    if (!s.tabs.some((t) => t.key === key)) return null;
    const removed = s.tabs.filter((t) => t.key !== key && !t.pinned);
    if (removed.length === 0) return null;
    const remaining = s.tabs.filter((t) => t.key === key || t.pinned);
    const closed = pushClosed(s.closed, removed);
    // Numa tela sem aba ativa (o Quadro, por exemplo), o usuário continua nela.
    const activeStillOpen = s.activeKey == null || remaining.some((t) => t.key === s.activeKey);
    const nextActive = activeStillOpen ? s.activeKey : (remaining.find((t) => t.key === key) ?? remaining[0]!).key;
    const splitKey = s.splitKey && s.splitKey !== nextActive && remaining.some((t) => t.key === s.splitKey) ? s.splitKey : null;
    if (activeStillOpen) {
      commit({ ...s, tabs: remaining, splitKey, closed });
      return null;
    }
    const target = remaining.find((t) => t.key === key) ?? remaining[0]!;
    commit({ tabs: remaining, activeKey: target.key, splitKey, closed });
    return target.href;
  },

  /** Fecha todas as abas não fixadas à direita de `key`. */
  closeRight(key: string): string | null {
    const s = current();
    const index = s.tabs.findIndex((t) => t.key === key);
    if (index === -1) return null;
    const removed = s.tabs.slice(index + 1).filter((t) => !t.pinned);
    if (removed.length === 0) return null;
    const remaining = s.tabs.filter((t, i) => i <= index || t.pinned);
    const closed = pushClosed(s.closed, removed);
    // Numa tela sem aba ativa (o Quadro, por exemplo), o usuário continua nela.
    const activeStillOpen = s.activeKey == null || remaining.some((t) => t.key === s.activeKey);
    const target = remaining[index] ?? remaining[remaining.length - 1]!;
    const nextActive = activeStillOpen ? s.activeKey : target.key;
    const splitKey = s.splitKey && s.splitKey !== nextActive && remaining.some((t) => t.key === s.splitKey) ? s.splitKey : null;
    if (activeStillOpen) {
      commit({ ...s, tabs: remaining, splitKey, closed });
      return null;
    }
    commit({ tabs: remaining, activeKey: target.key, splitKey, closed });
    return target.href;
  },

  /** Fecha todas as abas não fixadas; se não sobrar nenhuma, volta para a tela inicial. */
  closeAll(): string | null {
    const s = current();
    const removed = s.tabs.filter((t) => !t.pinned);
    if (removed.length === 0) return null;
    const pinned = s.tabs.filter((t) => t.pinned);
    const closed = pushClosed(s.closed, removed);
    if (pinned.length > 0) {
      const activeStillOpen = s.activeKey == null || pinned.some((t) => t.key === s.activeKey);
      const nextActive = activeStillOpen ? s.activeKey : pinned[0]!.key;
      const splitKey = s.splitKey && s.splitKey !== nextActive && pinned.some((t) => t.key === s.splitKey) ? s.splitKey : null;
      commit({ tabs: pinned, activeKey: nextActive, splitKey, closed });
      return activeStillOpen ? null : pinned[0]!.href;
    }
    const wasActive = s.activeKey !== null;
    commit({ tabs: [], activeKey: null, splitKey: null, closed });
    return wasActive ? "/" : null;
  },

  /** Fixa ou desafixa uma aba, mantendo as fixadas agrupadas no início da barra. */
  togglePin(key: string) {
    const s = current();
    if (!s.tabs.some((t) => t.key === key)) return;
    const updated = s.tabs.map((t) => {
      if (t.key !== key) return t;
      return t.pinned ? { key: t.key, href: t.href } : { ...t, pinned: true };
    });
    commit({ ...s, tabs: sortPinnedFirst(updated) });
  },

  /** Reordena arrastando `fromKey` para a posição de `toKey`, respeitando o grupo fixado/normal. */
  move(fromKey: string, toKey: string) {
    if (fromKey === toKey) return;
    const s = current();
    const fromIndex = s.tabs.findIndex((t) => t.key === fromKey);
    const toIndex = s.tabs.findIndex((t) => t.key === toKey);
    if (fromIndex === -1 || toIndex === -1) return;
    const from = s.tabs[fromIndex]!;
    const to = s.tabs[toIndex]!;
    if (Boolean(from.pinned) !== Boolean(to.pinned)) return;
    const tabs = [...s.tabs];
    tabs.splice(fromIndex, 1);
    tabs.splice(toIndex, 0, from);
    commit({ ...s, tabs });
  },

  /** Troca a aba de lugar com a vizinha do mesmo grupo (fixadas ou não). `false` se ela já está na ponta. */
  shift(key: string, delta: 1 | -1): boolean {
    const target = shiftTarget(current().tabs, key, delta);
    if (!target) return false;
    workbenchTabs.move(key, target);
    return true;
  },

  /** Devolve a aba seguinte ou anterior em relação à ativa (dando a volta); sem aba ativa, a primeira ou a última. */
  step(delta: 1 | -1): WorkbenchTab | null {
    const s = current();
    const index = s.tabs.findIndex((t) => t.key === s.activeKey);
    if (index === -1) return s.tabs.at(delta === 1 ? 0 : -1) ?? null;
    if (s.tabs.length <= 1) return null;
    const nextIndex = (index + delta + s.tabs.length) % s.tabs.length;
    return s.tabs[nextIndex] ?? null;
  },

  /** Reabre a última aba fechada (se houver) e devolve o destino. */
  reopenClosed(): WorkbenchTab | null {
    const s = current();
    if (s.closed.length === 0) return null;
    const closed = [...s.closed];
    const last = closed.pop()!;
    const existing = s.tabs.find((t) => identity(t.key) === identity(last.key));
    if (existing) {
      commit({ ...s, activeKey: existing.key, splitKey: s.splitKey === existing.key ? null : s.splitKey, closed });
      return existing;
    }
    const restored: WorkbenchTab = { key: last.key, href: last.href };
    const tabs = withinLimit([...s.tabs, restored], restored.key, s.splitKey);
    commit({ tabs, activeKey: restored.key, splitKey: s.splitKey, closed });
    return restored;
  },

  /** Abre a aba `key` no painel dividido ao lado (ou fecha se já estiver ali). */
  openSplit(key: string) {
    const s = current();
    if (!s.tabs.some((t) => t.key === key) || s.activeKey === key) return;
    commit({ ...s, splitKey: s.splitKey === key ? null : key });
  },

  /**
   * Põe a aba `key` no painel ao lado, a que foi solta ali. Se ela é a da visão principal, a vizinha toma o lugar dela, e o
   * `href` devolvido é para onde navegar. `false`: não há outra aba para ficar na visão principal.
   */
  splitWith(key: string): string | null | false {
    const s = current();
    const index = s.tabs.findIndex((t) => t.key === key);
    if (index === -1) return false;
    if (s.activeKey !== key) {
      commit({ ...s, splitKey: key });
      return null;
    }
    // A que já estava ao lado volta para a visão principal; senão, a vizinha.
    const main = s.tabs.find((t) => t.key === s.splitKey) ?? s.tabs[index + 1] ?? s.tabs[index - 1];
    if (!main) return false;
    commit({ ...s, activeKey: main.key, splitKey: key });
    return main.href;
  },

  /** Fecha o painel dividido, voltando a exibir só a aba principal. */
  closeSplit() {
    const s = current();
    if (s.splitKey === null) return;
    commit({ ...s, splitKey: null });
  },

  /** Relê do armazenamento; usado nos testes. */
  reset() {
    state = undefined;
    listeners.forEach((listener) => listener());
  },
};

export function useWorkbenchTabs(): WorkbenchTabsState {
  return useSyncExternalStore(subscribe, current);
}
