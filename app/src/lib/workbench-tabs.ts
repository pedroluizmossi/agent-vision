import { useSyncExternalStore } from "react";
import type { TabDrop } from "./tab-drag";

/**
 * Abas da área central do workbench (`av.workbenchTabs` no localStorage).
 * Guarda só as rotas abertas, quais estão fixadas e os grupos — nunca dados de tarefas, projetos ou histórico.
 */
export interface WorkbenchTab {
  /** Caminho da tela atual sem busca nem fragmento, usado também no painel dividido. */
  key: string;
  /** Destino completo do router (caminho + busca), atualizado quando os parâmetros mudam. */
  href: string;
  /** Abas fixadas ficam agrupadas à esquerda e não fecham em "Fechar outras" / "Fechar todas". */
  pinned?: boolean;
  /** O grupo da aba. As abas de um grupo ficam sempre juntas, e uma fixada não tem grupo. */
  group?: string;
}

/** Na ordem em que os grupos novos as recebem. São nomes: o tom de cada uma é o do tema. */
export const GROUP_COLORS = ["blue", "green", "amber", "pink", "violet", "cyan", "indigo", "neutral"] as const;
export type GroupColor = (typeof GROUP_COLORS)[number];

export interface TabGroup {
  id: string;
  /** Vazio: o grupo aparece só pela cor. */
  title: string;
  color: GroupColor;
  /** Recolhido, só o nome fica na barra, com a aba que está na tela. */
  collapsed?: boolean;
}

export interface WorkbenchTabsState {
  tabs: readonly WorkbenchTab[];
  /** Inclui os que só têm abas fechadas, para "Reabrir aba fechada" devolvê-las ao grupo. */
  groups: readonly TabGroup[];
  activeKey: string | null;
  /** Aba aberta lado a lado no painel dividido do workbench (`null` quando sem divisão). */
  splitKey: string | null;
  /** Pilha em memória das últimas abas fechadas, para "Reabrir aba fechada". */
  closed: readonly WorkbenchTab[];
}

const KEY = "av.workbenchTabs";
const MAX_TABS = 30;
const MAX_CLOSED = 10;
const MAX_TITLE = 40;

const EMPTY: WorkbenchTabsState = { tabs: [], groups: [], activeKey: null, splitKey: null, closed: [] };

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
export function tabIdentity(key: string): string {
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

/** Fixadas primeiro, e as de um mesmo grupo juntas, onde está a primeira delas. */
function arrange(tabs: readonly WorkbenchTab[]): WorkbenchTab[] {
  const regular = tabs.filter((t) => !t.pinned);
  return [
    ...tabs.filter((t) => t.pinned),
    ...regular.flatMap((t, i) => {
      if (!t.group) return [t];
      return regular.findIndex((o) => o.group === t.group) === i ? regular.filter((o) => o.group === t.group) : [];
    }),
  ];
}

/** A aba sem `group` nem `pinned`, ou só no grupo dado. */
function plain({ key, href }: WorkbenchTab, group?: string): WorkbenchTab {
  return group ? { key, href, group } : { key, href };
}

/** Tira `key` de onde está e a põe logo depois da última aba de `group`. */
function placeAfter(tabs: readonly WorkbenchTab[], group: string, tab: WorkbenchTab): WorkbenchTab[] {
  const rest = tabs.filter((t) => t.key !== tab.key);
  const last = rest.findLastIndex((t) => t.group === group);
  return last === -1 ? arrange([...rest, tab]) : [...rest.slice(0, last + 1), tab, ...rest.slice(last + 1)];
}

/** As abas que aparecem na barra: num grupo recolhido, só a que está na tela (na principal ou ao lado). */
export function visibleTabs({ tabs, groups, activeKey, splitKey }: Pick<WorkbenchTabsState, "tabs" | "groups" | "activeKey" | "splitKey">): readonly WorkbenchTab[] {
  const collapsed = new Set(groups.filter((g) => g.collapsed).map((g) => g.id));
  if (collapsed.size === 0) return tabs;
  return tabs.filter((t) => !t.group || !collapsed.has(t.group) || t.key === activeKey || t.key === splitKey);
}

/**
 * No teto, sai a aba não fixada mais antiga que não está em `keep` (a que abre agora e a do painel dividido), e ela vai para as
 * fechadas. As de um grupo só saem quando não há outra: num recolhido, ninguém a veria sumir.
 */
function withinLimit(tabs: WorkbenchTab[], closed: readonly WorkbenchTab[], ...keep: (string | null)[]): Pick<WorkbenchTabsState, "tabs" | "closed"> {
  const free = (t: WorkbenchTab) => !t.pinned && !keep.includes(t.key);
  const oldest = tabs.length <= MAX_TABS ? undefined : tabs.find((t) => free(t) && !t.group) ?? tabs.find(free);
  return oldest ? { tabs: tabs.filter((t) => t !== oldest), closed: pushClosed(closed, [oldest]) } : { tabs, closed };
}

function readGroups(raw: unknown): TabGroup[] {
  if (!Array.isArray(raw)) return [];
  const out: TabGroup[] = [];
  for (const item of raw as (Partial<Record<keyof TabGroup, unknown>> | null)[]) {
    if (typeof item?.id !== "string" || !item.id || out.some((g) => g.id === item.id)) continue;
    out.push({
      id: item.id,
      title: typeof item.title === "string" ? item.title.slice(0, MAX_TITLE) : "",
      color: GROUP_COLORS.find((c) => c === item.color) ?? "neutral",
      ...(item.collapsed === true && { collapsed: true }),
    });
  }
  return out;
}

function readTabs(raw: unknown, active: string | null, groups: readonly TabGroup[]): WorkbenchTab[] {
  if (!Array.isArray(raw)) return [];
  const out: WorkbenchTab[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const href = typeof (item as { href?: unknown }).href === "string" ? normalizeHref((item as { href: string }).href) : null;
    if (!href) continue;
    const key = tabKeyOf(href);
    if (isEphemeral(key) || isPrimaryNavKey(key)) continue;
    const pinned = (item as { pinned?: unknown }).pinned === true;
    const existing = out.find((tab) => tabIdentity(tab.key) === tabIdentity(key));
    if (existing) {
      if (pinned) {
        existing.pinned = true;
        delete existing.group;
      }
      if (key === active) Object.assign(existing, { key, href });
      continue;
    }
    const group = groups.find((g) => g.id === (item as { group?: unknown }).group)?.id;
    out.push(pinned ? { key, href, pinned: true } : plain({ key, href }, group));
    if (out.length >= MAX_TABS) break;
  }
  return arrange(out);
}

/** Só os grupos que ainda têm alguma das abas dadas. */
function usedGroups(groups: readonly TabGroup[], tabs: readonly WorkbenchTab[]): readonly TabGroup[] {
  const used = new Set(tabs.map((t) => t.group));
  return groups.every((g) => used.has(g.id)) ? groups : groups.filter((g) => used.has(g.id));
}

function load(): WorkbenchTabsState {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (!saved || typeof saved !== "object") return EMPTY;
    const savedActive = typeof (saved as { activeKey?: unknown }).activeKey === "string"
      ? (saved as { activeKey: string }).activeKey
      : null;
    const groups = readGroups(saved.groups);
    const tabs = readTabs(saved.tabs, savedActive, groups);
    const activeKey = savedActive && tabs.some((t) => t.key === savedActive)
      ? savedActive
      : (tabs[0]?.key ?? null);
    const savedSplit = typeof (saved as { splitKey?: unknown }).splitKey === "string"
      ? (saved as { splitKey: string }).splitKey
      : null;
    const splitKey = savedSplit && savedSplit !== activeKey && tabs.some((t) => t.key === savedSplit)
      ? savedSplit
      : null;
    return { tabs, groups: usedGroups(groups, tabs), activeKey, splitKey, closed: [] };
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
    localStorage.setItem(KEY, JSON.stringify({ tabs, groups: usedGroups(next.groups, tabs), activeKey, splitKey }));
  } catch {
    // Armazenamento indisponível (janela privada): segue só em memória.
  }
}

let state: WorkbenchTabsState | undefined;
const listeners = new Set<() => void>();

function current(): WorkbenchTabsState {
  return (state ??= load());
}

function commit(change: WorkbenchTabsState) {
  if (change === state) return;
  const next = { ...change, groups: usedGroups(change.groups, [...change.tabs, ...change.closed]) };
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
  const keys = new Set(keep.map((t) => tabIdentity(t.key)));
  return [...closed.filter((t) => !keys.has(tabIdentity(t.key))), ...keep].slice(-MAX_CLOSED);
}

/** A aba que assume quando a de `removedIndex` fecha: a seguinte ou a anterior, de preferência fora de um grupo recolhido. */
function neighborHref(tabs: readonly WorkbenchTab[], removedIndex: number, groups: readonly TabGroup[]): string {
  const shown = new Set(visibleTabs({ tabs, groups, activeKey: null, splitKey: null }));
  const next = tabs.slice(removedIndex).find((t) => shown.has(t))
    ?? tabs.slice(0, removedIndex).findLast((t) => shown.has(t))
    ?? tabs[Math.min(removedIndex, tabs.length - 1)];
  return next?.href ?? "/";
}

/** O grupo da aba que acabou de parar em `index`: entre duas do mesmo grupo, entra nele; longe das do seu, sai. */
function groupAt(tabs: readonly WorkbenchTab[], index: number): string | undefined {
  const own = tabs[index]!.group;
  const left = tabs[index - 1]?.group;
  const right = tabs[index + 1]?.group;
  if (left && left === right) return left;
  const alone = tabs.filter((t) => t.group === own).length === 1;
  return own && (alone || left === own || right === own) ? own : undefined;
}

/** As peças entre as quais um grupo anda: cada aba solta e cada grupo inteiro, sem as fixadas. */
function blocksOf(tabs: readonly WorkbenchTab[]): WorkbenchTab[][] {
  const blocks: WorkbenchTab[][] = [];
  for (const tab of tabs) {
    if (tab.pinned) continue;
    if (tab.group && blocks.at(-1)?.[0]!.group === tab.group) blocks.at(-1)!.push(tab);
    else blocks.push([tab]);
  }
  return blocks;
}

export function canShiftGroup(tabs: readonly WorkbenchTab[], id: string, delta: 1 | -1): boolean {
  const blocks = blocksOf(tabs);
  const from = blocks.findIndex(([first]) => first!.group === id);
  return from !== -1 && blocks[from + delta] !== undefined;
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
    const index = s.tabs.findIndex((t) => tabIdentity(t.key) === tabIdentity(key));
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
    commit({ ...s, ...withinLimit([...s.tabs, { key, href }], s.closed, key, s.splitKey), activeKey: key });
  },

  /** A tela da aba ativa virou outra (a sessão que passou a ser um chat): a aba segue com o endereço novo, no lugar dela. */
  replaceActive(from: string, rawHref: string) {
    const href = normalizeHref(rawHref);
    const key = tabKeyOf(href);
    const s = current();
    if (s.activeKey !== from || s.tabs.some((t) => tabIdentity(t.key) === tabIdentity(key))) return;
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
      commit({ ...s, tabs: [], activeKey: null, splitKey: null, closed });
      return s.activeKey === key ? "/" : null;
    }
    const splitKey = s.splitKey && s.splitKey !== key && remaining.some((t) => t.key === s.splitKey) ? s.splitKey : null;
    if (s.activeKey !== key) {
      commit({ ...s, tabs: remaining, splitKey, closed });
      return null;
    }
    const nextHref = neighborHref(remaining, index, s.groups);
    const nextActive = tabKeyOf(nextHref);
    commit({ ...s, tabs: remaining, activeKey: nextActive, splitKey: splitKey === nextActive ? null : splitKey, closed });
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
    commit({ ...s, tabs: remaining, activeKey: target.key, splitKey, closed });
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
    commit({ ...s, tabs: remaining, activeKey: target.key, splitKey, closed });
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
      commit({ ...s, tabs: pinned, activeKey: nextActive, splitKey, closed });
      return activeStillOpen ? null : pinned[0]!.href;
    }
    const wasActive = s.activeKey !== null;
    commit({ ...s, tabs: [], activeKey: null, splitKey: null, closed });
    return wasActive ? "/" : null;
  },

  /** Fixa ou desafixa uma aba, mantendo as fixadas agrupadas no início da barra. */
  togglePin(key: string) {
    const s = current();
    if (!s.tabs.some((t) => t.key === key)) return;
    const updated = s.tabs.map((t) => {
      if (t.key !== key) return t;
      return t.pinned ? plain(t) : { ...plain(t), pinned: true };
    });
    commit({ ...s, tabs: arrange(updated) });
  },

  /** Leva `fromKey` para a posição de `toKey`, sem misturar fixadas e normais. O lugar novo decide o grupo dela. */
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
    if (!from.pinned) tabs[toIndex] = plain(from, groupAt(tabs, toIndex));
    commit({ ...s, tabs });
  },

  /** Põe a aba onde ela foi solta na barra: a posição e o grupo que o arraste mostrava. */
  drop(key: string, { after, group }: TabDrop) {
    const s = current();
    const from = s.tabs.findIndex((t) => t.key === key);
    if (from === -1) return;
    const tab = s.tabs[from]!;
    const rest = s.tabs.filter((t) => t.key !== key);
    let at: number;
    if (!after) at = tab.pinned ? 0 : rest.filter((t) => t.pinned).length;
    else if ("tab" in after) at = rest.findIndex((t) => t.key === after.tab) + 1;
    else {
      const first = rest.findIndex((t) => t.group === after.chip);
      // Sem outra aba, o grupo era só dela: o lugar é o mesmo.
      at = first === -1 ? from : group === after.chip && !after.collapsed ? first : rest.findLastIndex((t) => t.group === after.chip) + 1;
    }
    // Fora do grupo, ela não pode ficar entre as abas recolhidas dele.
    const inside = rest[at - 1]?.group;
    if (inside && inside !== group && rest[at]?.group === inside) at = rest.findLastIndex((t) => t.group === inside) + 1;
    rest.splice(at, 0, tab.pinned ? tab : plain(tab, group));
    commit({ ...s, tabs: rest });
  },

  /**
   * Troca a aba de lugar com a vizinha do mesmo grupo (fixadas ou não). `false` se ela já está na ponta. Um grupo recolhido é uma
   * peça só: a aba passa por ele inteiro, e a que está à vista dentro dele o leva junto.
   */
  shift(key: string, delta: 1 | -1): boolean {
    const s = current();
    const target = shiftTarget(visibleTabs(s), key, delta);
    if (!target) return false;
    const shut = (id: string | undefined) => id !== undefined && s.groups.some((g) => g.id === id && g.collapsed);
    const from = s.tabs.findIndex((t) => t.key === key);
    const tab = s.tabs[from]!;
    if (shut(tab.group) && s.tabs.find((t) => t.key === target)!.group !== tab.group) {
      workbenchTabs.shiftGroup(tab.group!, delta);
      return true;
    }
    const passed = s.tabs[from + delta]?.group;
    if (passed !== tab.group && shut(passed)) {
      const tabs = s.tabs.filter((t) => t.key !== key);
      const at = delta === 1 ? tabs.findLastIndex((t) => t.group === passed) + 1 : tabs.findIndex((t) => t.group === passed);
      tabs.splice(at, 0, tab);
      tabs[at] = plain(tab, groupAt(tabs, at));
      commit({ ...s, tabs });
      return true;
    }
    workbenchTabs.move(key, target);
    return true;
  },

  /** Devolve a aba seguinte ou anterior em relação à ativa (dando a volta); sem aba ativa, a primeira ou a última. */
  step(delta: 1 | -1): WorkbenchTab | null {
    const s = current();
    const tabs = visibleTabs(s);
    const index = tabs.findIndex((t) => t.key === s.activeKey);
    if (index === -1) return tabs.at(delta === 1 ? 0 : -1) ?? null;
    if (tabs.length <= 1) return null;
    return tabs[(index + delta + tabs.length) % tabs.length] ?? null;
  },

  /** Reabre a última aba fechada (se houver) e devolve o destino. */
  reopenClosed(): WorkbenchTab | null {
    const s = current();
    if (s.closed.length === 0) return null;
    const closed = [...s.closed];
    const last = closed.pop()!;
    const existing = s.tabs.find((t) => tabIdentity(t.key) === tabIdentity(last.key));
    if (existing) {
      commit({ ...s, activeKey: existing.key, splitKey: s.splitKey === existing.key ? null : s.splitKey, closed });
      return existing;
    }
    const restored = plain(last, last.group);
    const reopened = last.group ? placeAfter(s.tabs, last.group, restored) : [...s.tabs, restored];
    commit({ ...s, ...withinLimit(reopened, closed, restored.key, s.splitKey), activeKey: restored.key, splitKey: s.splitKey });
    return restored;
  },

  /** Põe a aba num grupo novo, com a primeira cor livre, e devolve o id dele. */
  createGroup(key: string): string | null {
    const s = current();
    const tab = s.tabs.find((t) => t.key === key);
    if (!tab) return null;
    const id = `g${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
    const inUse = new Set(usedGroups(s.groups, s.tabs).map((g) => g.color));
    const color = GROUP_COLORS.find((c) => !inUse.has(c)) ?? GROUP_COLORS[s.groups.length % GROUP_COLORS.length]!;
    const moved = plain(tab, id);
    // Dentro de outro grupo, a aba o partiria em dois: ela vai para depois dele.
    const tabs = tab.group ? placeAfter(s.tabs, tab.group, moved) : arrange(s.tabs.map((t) => (t === tab ? moved : t)));
    commit({ ...s, tabs, groups: [...s.groups, { id, title: "", color }] });
    return id;
  },

  /** Leva a aba para o fim do grupo `id`; com `null`, tira do grupo em que está e a deixa logo depois dele. */
  setGroup(key: string, id: string | null) {
    const s = current();
    const tab = s.tabs.find((t) => t.key === key);
    if (!tab || (tab.group ?? null) === id || (id && !s.tabs.some((t) => t.group === id))) return;
    commit({ ...s, tabs: placeAfter(s.tabs, id ?? tab.group!, plain(tab, id ?? undefined)) });
  },

  updateGroup(id: string, change: Partial<Pick<TabGroup, "title" | "color" | "collapsed">>) {
    const s = current();
    const title = change.title?.slice(0, MAX_TITLE);
    commit({ ...s, groups: s.groups.map((g) => (g.id === id ? { ...g, ...change, title: title ?? g.title } : g)) });
  },

  /** Desfaz o grupo: as abas ficam onde estão. */
  ungroup(id: string) {
    const s = current();
    const free = (t: WorkbenchTab) => (t.group === id ? plain(t) : t);
    commit({ ...s, tabs: s.tabs.map(free), closed: s.closed.map(free) });
  },

  /** Fecha as abas do grupo. Devolve o `href` de destino se a ativa era uma delas. */
  closeGroup(id: string): string | null {
    const s = current();
    const index = s.tabs.findIndex((t) => t.group === id);
    if (index === -1) return null;
    const remaining = s.tabs.filter((t) => t.group !== id);
    const closed = pushClosed(s.closed, s.tabs.filter((t) => t.group === id));
    const has = (key: string | null) => remaining.some((t) => t.key === key);
    const leaves = s.activeKey !== null && !has(s.activeKey);
    const href = leaves ? neighborHref(remaining, index, s.groups) : null;
    const activeKey = !leaves ? s.activeKey : remaining.length ? tabKeyOf(href!) : null;
    commit({ ...s, tabs: remaining, closed, activeKey, splitKey: has(s.splitKey) && s.splitKey !== activeKey ? s.splitKey : null });
    return href;
  },

  /** Leva o grupo inteiro para a posição `to` entre as abas soltas e os outros grupos. */
  moveGroup(id: string, to: number) {
    const s = current();
    const blocks = blocksOf(s.tabs);
    const from = blocks.findIndex(([first]) => first!.group === id);
    if (from === -1 || to === from || !blocks[to]) return;
    blocks.splice(to, 0, ...blocks.splice(from, 1));
    commit({ ...s, tabs: [...s.tabs.filter((t) => t.pinned), ...blocks.flat()] });
  },

  /** Troca o grupo inteiro de lugar com o vizinho, que pode ser outro grupo. */
  shiftGroup(id: string, delta: 1 | -1) {
    const from = blocksOf(current().tabs).findIndex(([first]) => first!.group === id);
    if (from !== -1) workbenchTabs.moveGroup(id, from + delta);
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
