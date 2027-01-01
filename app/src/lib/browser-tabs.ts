// A ordem, as fixadas e as fechadas do Navegador. Quem abre e fecha abas é o app desktop ou o plugin; isto é só como o painel as mostra,
// e vale enquanto o app está aberto, como as próprias abas.
import { useSyncExternalStore } from "react";
import { type BrowserTab, isBlank } from "@/lib/browser-plugin";

export interface TabGroup {
  /** `pinned`, `mine` ou o id da tarefa. */
  key: string;
  task?: string;
  tabs: BrowserTab[];
}

interface Closed {
  url: string;
  title: string;
}

interface Arrangement {
  order: readonly string[];
  pinned: readonly string[];
  closed: readonly Closed[];
}

const MAX_CLOSED = 20;
const EMPTY: Arrangement = { order: [], pinned: [], closed: [] };
let now = EMPTY;
const listeners = new Set<() => void>();
const set = (next: Partial<Arrangement>) => {
  now = { ...now, ...next };
  for (const listener of listeners) listener();
};

/** A tarefa dona da aba: a que chegou por último. */
export const ownerOf = (tab: BrowserTab) => tab.tasks?.at(-1);

/** As fixadas, as do usuário e as de cada tarefa, cada grupo na ordem em que o usuário as pôs. A aba nova fica no fim do grupo. */
export function groupTabs(tabs: readonly BrowserTab[], order: readonly string[], pinned: readonly string[]): TabGroup[] {
  const place = new Map(order.map((id, at) => [id, at]));
  const sorted = tabs.map((tab, at) => ({ tab, at: place.get(tab.id) ?? order.length + at })).sort((a, b) => a.at - b.at);
  const groups = new Map<string, TabGroup>([["pinned", { key: "pinned", tabs: [] }], ["mine", { key: "mine", tabs: [] }]]);
  for (const { tab } of sorted) {
    const task = ownerOf(tab);
    const key = pinned.includes(tab.id) ? "pinned" : task ?? "mine";
    if (!groups.has(key)) groups.set(key, { key, task, tabs: [] });
    groups.get(key)!.tabs.push(tab);
  }
  return [...groups.values()].filter((group) => group.tabs.length > 0);
}

/** A ordem com `id` no lugar de `target`: depois dela se vinha antes, e antes dela se vinha depois. */
export function moveTo(ids: readonly string[], id: string, target: string): string[] {
  const to = ids.indexOf(target);
  if (to === -1 || !ids.includes(id)) return [...ids];
  const rest = ids.filter((other) => other !== id);
  rest.splice(to, 0, id);
  return rest;
}

/** A que fica à vista quando `closing` fecham: a seguinte na tela, ou a anterior. `undefined` se a atual continua. */
export function nextAfter(shown: readonly BrowserTab[], closing: readonly string[]): string | undefined {
  const at = shown.findIndex((tab) => tab.active);
  if (at === -1 || !closing.includes(shown[at]!.id)) return undefined;
  const stays = (tab: BrowserTab) => !closing.includes(tab.id);
  return (shown.slice(at + 1).find(stays) ?? shown.slice(0, at).findLast(stays))?.id;
}

export const browserTabs = {
  /** Guarda a ordem em que as abas apareceram: a lista do Chrome sem janela põe na frente a usada por último, e elas mudariam de lugar a cada clique. */
  see: (ids: readonly string[]) => {
    // O painel que acabou de abrir ainda não tem a lista: vazia, ela apagaria a ordem escolhida.
    if (!ids.length) return;
    const order = [...now.order.filter((id) => ids.includes(id)), ...ids.filter((id) => !now.order.includes(id))];
    if (order.join() !== now.order.join()) set({ order });
  },
  /** `shown` são os ids na ordem da tela. */
  move: (shown: readonly string[], id: string, target: string) => set({ order: moveTo(shown, id, target) }),
  togglePin: (id: string) => set({ pinned: now.pinned.includes(id) ? now.pinned.filter((other) => other !== id) : [...now.pinned, id] }),
  remember: (tabs: readonly BrowserTab[]) => {
    const pages = tabs.filter((tab) => !isBlank(tab)).map(({ url, title }) => ({ url, title }));
    if (pages.length) set({ closed: [...now.closed, ...pages].slice(-MAX_CLOSED) });
  },
  /** Tira da lista e devolve a última fechada. */
  takeClosed: (): Closed | undefined => {
    const last = now.closed.at(-1);
    if (last) set({ closed: now.closed.slice(0, -1) });
    return last;
  },
  reset: () => set(EMPTY),
};

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export function useBrowserArrangement() {
  return useSyncExternalStore(subscribe, () => now);
}
