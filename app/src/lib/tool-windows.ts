import { useSyncExternalStore } from "react";

/**
 * Janelas de ferramentas (tool windows), como no IntelliJ: cada uma tem uma posição (esquerda,
 * direita ou embaixo), fica encaixada ali ou flutuando, e no máximo uma por posição aparece de cada
 * vez. Os tamanhos ficam com o `Resizable` do shell (`av.layout.workbench*`); aqui fica o resto, em
 * `av.layout.windows`. O conteúdo de cada janela é montado pelo shell (`components/workbench`).
 */
export type Anchor = "left" | "right" | "bottom";
export type Mode = "docked" | "floating";

export const ANCHORS: readonly Anchor[] = ["left", "right", "bottom"];

export interface ToolWindowSpec {
  id: string;
  /** Chave i18n do nome. */
  title: string;
  anchor: Anchor;
  /** Tamanho inicial encaixada, em px (largura nas laterais, altura embaixo). */
  size: number;
  minSize: number;
  visible: boolean;
  /** Pode flutuar sobre a tela (o conteúdo sabe se posicionar sozinho). */
  floating?: boolean;
  mode?: Mode;
}

export const TOOL_WINDOWS: readonly ToolWindowSpec[] = [
  { id: "projects", title: "sidebar.projects", anchor: "left", size: 280, minSize: 200, visible: true },
  { id: "console", title: "panel.title", anchor: "bottom", size: 300, minSize: 120, visible: false },
  { id: "help", title: "help.title", anchor: "right", size: 416, minSize: 320, visible: false, floating: true, mode: "floating" },
  { id: "services", title: "services.title", anchor: "bottom", size: 320, minSize: 160, visible: false },
  { id: "workItems", title: "workItems.title", anchor: "right", size: 380, minSize: 280, visible: false },
  { id: "activity", title: "activity.title", anchor: "right", size: 340, minSize: 260, visible: false },
  { id: "plugins", title: "plugins.window", anchor: "right", size: 380, minSize: 300, visible: false },
  // Os plugins que pedem o lado esquerdo (`side`), como uma árvore de arquivos: convivem com os da direita.
  { id: "pluginsLeft", title: "plugins.windowLeft", anchor: "left", size: 280, minSize: 200, visible: false },
  { id: "review", title: "reviewQueue.title", anchor: "right", size: 360, minSize: 280, visible: false },
  // Só recebe as telas que o usuário põe embaixo: nenhum plugin pede este lado.
  { id: "pluginsBottom", title: "plugins.windowBottom", anchor: "bottom", size: 320, minSize: 160, visible: false },
];

/** A janela que mostra as telas de plugin de cada posição. Ela não sai do lugar: quem muda de posição é cada tela. */
export const PLUGIN_WINDOW = { left: "pluginsLeft", right: "plugins", bottom: "pluginsBottom" } as const satisfies Record<Anchor, string>;
export type PluginWindowId = (typeof PLUGIN_WINDOW)[Anchor];
/** O lado que o manifesto da tela pede (`side`), pela janela dele. */
export type PluginHomeId = "plugins" | "pluginsLeft";
const PLUGIN_HOMES: readonly PluginHomeId[] = ["plugins", "pluginsLeft"];
export const isPluginWindow = (id: unknown): id is PluginWindowId => Object.values(PLUGIN_WINDOW).includes(id as PluginWindowId);
const isHome = (id: string): id is PluginHomeId => PLUGIN_HOMES.includes(id as PluginHomeId);

/** O lugar de um botão nas faixas. */
export interface Spot {
  anchor: Anchor;
  order: number;
}

export interface ToolWindowState {
  anchor: Anchor;
  order: number;
  mode: Mode;
}

export interface Layout {
  v: 1;
  windows: Record<string, ToolWindowState>;
  /** Onde ficam as telas de plugin que o usuário não moveu, pelo lado que o manifesto pede. */
  homes: Record<PluginHomeId, Spot>;
  /** As telas de plugin que têm lugar próprio, por `plugin/tela`. */
  screens: Record<string, Spot>;
  /** A janela encaixada que aparece em cada posição. */
  visible: Record<Anchor, string | null>;
  /** Janelas flutuantes abertas. */
  floating: string[];
  /** Janela encaixada que ocupa a área da tela atual (que continua montada, escondida). */
  maximized: string | null;
  /** O que estava aberto antes de "esconder todas"; repetir o comando restaura. */
  stashed: { visible: Record<Anchor, string | null>; floating: string[] } | null;
}

/** O lugar dos ícones das faixas, o que é compartilhado entre janelas (abrindo ou não). */
export type StripePlaces = Pick<Layout, "windows" | "homes" | "screens">;

export const LAYOUT_KEY = "av.layout.windows";
const LEGACY_PANEL_KEY = "av.layout.panel";

const specOf = (id: string) => TOOL_WINDOWS.find((spec) => spec.id === id);
const isAnchor = (value: unknown): value is Anchor => ANCHORS.includes(value as Anchor);
const isRecord = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

const homesOf = (windows: Record<string, ToolWindowState>): Layout["homes"] => {
  const home = (id: PluginHomeId): Spot => ({ anchor: windows[id]!.anchor, order: windows[id]!.order });
  return { plugins: home("plugins"), pluginsLeft: home("pluginsLeft") };
};

export const placesOf = (layout: Layout): StripePlaces => ({
  windows: layout.windows,
  homes: layout.homes,
  screens: layout.screens,
});

function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (isRecord(value)) {
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`).join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

/** Igualdade pelo conteúdo, sem depender da ordem das chaves. */
export function samePlaces(a: StripePlaces, b: StripePlaces): boolean {
  return canonical(a) === canonical(b);
}

export function defaultLayout(): Layout {
  const windows: Record<string, ToolWindowState> = {};
  const visible: Record<Anchor, string | null> = { left: null, right: null, bottom: null };
  const floating: string[] = [];
  TOOL_WINDOWS.forEach((spec, order) => {
    const mode = spec.mode ?? "docked";
    windows[spec.id] = { anchor: spec.anchor, order, mode };
    if (!spec.visible) return;
    if (mode === "floating") floating.push(spec.id);
    else visible[spec.anchor] ??= spec.id;
  });
  return { v: 1, windows, homes: homesOf(windows), screens: {}, visible, floating, maximized: null, stashed: null };
}

function readVisible(value: unknown, windows: Record<string, ToolWindowState>, mode: Mode): Record<Anchor, string | null> {
  const out: Record<Anchor, string | null> = { left: null, right: null, bottom: null };
  if (!isRecord(value)) return out;
  for (const anchor of ANCHORS) {
    // Antes de cada tela ter o seu lugar, a janela de plugins inteira mudava de posição.
    const id = isPluginWindow(value[anchor]) ? PLUGIN_WINDOW[anchor] : value[anchor];
    if (typeof id === "string" && windows[id]?.anchor === anchor && windows[id].mode === mode) out[anchor] = id;
  }
  return out;
}

const readFloating = (value: unknown, windows: Record<string, ToolWindowState>) =>
  (Array.isArray(value) ? value : []).filter(
    (id, i, list): id is string => typeof id === "string" && windows[id]?.mode === "floating" && list.indexOf(id) === i,
  );

function readSpot(value: unknown): Spot | null {
  if (!isRecord(value) || !isAnchor(value.anchor) || typeof value.order !== "number" || !Number.isFinite(value.order)) return null;
  return { anchor: value.anchor, order: value.order };
}

/** Confere o que veio do armazenamento: janelas desconhecidas saem, as novas entram no padrão. */
export function readLayout(raw: unknown): Layout {
  const base = defaultLayout();
  if (!isRecord(raw) || raw.v !== 1) return base;
  const windows = { ...base.windows };
  if (isRecord(raw.windows)) {
    for (const [id, value] of Object.entries(raw.windows)) {
      const spec = specOf(id);
      if (!spec || !isRecord(value)) continue;
      windows[id] = {
        anchor: isAnchor(value.anchor) ? value.anchor : spec.anchor,
        order: typeof value.order === "number" && Number.isFinite(value.order) ? value.order : windows[id]!.order,
        mode: value.mode === "floating" && spec.floating ? "floating" : "docked",
      };
    }
  }
  // Um layout de antes dos lugares por tela: as telas continuam onde a janela delas estava.
  const homes = homesOf(windows);
  if (isRecord(raw.homes)) for (const id of PLUGIN_HOMES) homes[id] = readSpot(raw.homes[id]) ?? base.homes[id];
  for (const anchor of ANCHORS) windows[PLUGIN_WINDOW[anchor]] = { ...windows[PLUGIN_WINDOW[anchor]]!, anchor };
  const screens: Layout["screens"] = {};
  for (const [key, value] of Object.entries(isRecord(raw.screens) ? raw.screens : {})) {
    const spot = readSpot(value);
    if (spot && key.includes("/")) screens[key] = spot;
  }
  const visible = readVisible(raw.visible, windows, "docked");
  const floating = readFloating(raw.floating, windows);
  const shownAt = isRecord(raw.visible) ? raw.visible : {};
  const full = ANCHORS.find((anchor) => typeof raw.maximized === "string" && shownAt[anchor] === raw.maximized);
  const maximized = full ? visible[full] : null;
  const stashed = isRecord(raw.stashed)
    ? { visible: readVisible(raw.stashed.visible, windows, "docked"), floating: readFloating(raw.stashed.floating, windows) }
    : null;
  return { v: 1, windows, homes, screens, visible, floating, maximized, stashed };
}

/** O lugar salvo ou vindo do daemon, ou `null` se não tiver nem `windows` para conferir. */
export function readPlaces(raw: unknown): StripePlaces | null {
  if (!isRecord(raw) || !isRecord(raw.windows)) return null;
  return placesOf(readLayout({ ...raw, v: 1 }));
}

function readJson(key: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

/** Primeira vez com o gerenciador: o painel de baixo aberto ou em tela cheia continua assim. */
function migrate(): Layout {
  const layout = defaultLayout();
  const panel = readJson(LEGACY_PANEL_KEY);
  if (isRecord(panel) && panel.open === true) {
    layout.visible.bottom = "console";
    if (panel.maximized === true) layout.maximized = "console";
  }
  return layout;
}

function load(): Layout {
  const raw = readJson(LAYOUT_KEY);
  return raw === null ? migrate() : readLayout(raw);
}

let state: Layout | null = null;
let focusRequest: string | null = null;
const listeners = new Set<() => void>();
const placedListeners = new Set<(places: StripePlaces) => void>();
const arrivedListeners = new Set<(before: Layout) => void>();

const current = (): Layout => (state ??= load());

function set(next: Layout) {
  state = next;
  try {
    localStorage.setItem(LAYOUT_KEY, JSON.stringify(next));
  } catch {
    // Armazenamento indisponível: o layout vale só nesta visita.
  }
  listeners.forEach((listener) => listener());
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

function notifyPlaced(before: Layout, after: Layout) {
  if (samePlaces(placesOf(before), placesOf(after))) return;
  const places = placesOf(after);
  for (const listener of placedListeners) listener(places);
}

export function useLayout(): Layout {
  return useSyncExternalStore(subscribe, current);
}

export function isVisible(layout: Layout, id: string): boolean {
  return layout.floating.includes(id) || Object.values(layout.visible).includes(id);
}

/**
 * O que o layout guarda numa posição, na ordem das faixas: as janelas, as telas de plugin com lugar próprio e, em `plugins` e
 * `pluginsLeft`, o lugar das telas que ninguém moveu.
 */
export function windowsAt(layout: Layout, anchor: Anchor): string[] {
  const windows = Object.entries(layout.windows).filter(([id]) => !isPluginWindow(id));
  return [...windows, ...Object.entries(layout.homes), ...Object.entries(layout.screens)]
    .filter(([, spot]) => spot.anchor === anchor)
    .sort(([, a], [, b]) => a.order - b.order)
    .map(([id]) => id);
}

export interface PluginScreenSpec {
  key: string;
  home: PluginHomeId;
}

export const screenAnchor = (layout: Layout, { key, home }: PluginScreenSpec): Anchor => (layout.screens[key] ?? layout.homes[home]).anchor;

/** Os botões de uma posição: os ids das janelas e as chaves (`plugin/tela`) das telas de plugin. */
export function stripeAt(layout: Layout, anchor: Anchor, available: readonly string[], screens: readonly PluginScreenSpec[]): string[] {
  return windowsAt(layout, anchor).flatMap((id) => {
    if (isHome(id)) return screens.filter((s) => s.home === id && !layout.screens[s.key]).map((s) => s.key);
    return available.includes(id) || screens.some((s) => s.key === id) ? [id] : [];
  });
}

const selector = (id: string) => `[data-tool-window="${id}"]`;

/** O foco estava dentro da janela que vai sumir: volta para a tela principal. */
function rescueFocus(ids: readonly string[]) {
  const active = document.activeElement;
  if (!active || !ids.some((id) => active.closest(selector(id)))) return;
  queueMicrotask(() => document.querySelector<HTMLElement>("[data-workbench-main]")?.focus());
}

function without(layout: Layout, id: string): Layout {
  const visible = { ...layout.visible };
  for (const anchor of ANCHORS) if (visible[anchor] === id) visible[anchor] = null;
  return {
    ...layout,
    visible,
    floating: layout.floating.filter((f) => f !== id),
    maximized: layout.maximized === id ? null : layout.maximized,
  };
}

function shown(layout: Layout, id: string): Layout {
  const window = layout.windows[id];
  if (!window) return layout;
  if (window.mode === "floating") {
    return { ...layout, floating: layout.floating.includes(id) ? layout.floating : [...layout.floating, id], stashed: null };
  }
  const previous = layout.visible[window.anchor];
  return {
    ...layout,
    visible: { ...layout.visible, [window.anchor]: id },
    maximized: layout.maximized === previous && previous !== id ? null : layout.maximized,
    stashed: null,
  };
}

export const toolWindows = {
  get: current,
  /** Mostra a janela (trocando a que estava na mesma posição); `focus` leva o foco para ela. */
  show(id: string, options: { focus?: boolean } = {}) {
    const layout = current();
    const replaced = layout.windows[id]?.mode === "docked" ? layout.visible[layout.windows[id]!.anchor] : null;
    if (replaced && replaced !== id) rescueFocus([replaced]);
    if (options.focus) focusRequest = id;
    set(shown(layout, id));
  },
  hide(id: string) {
    rescueFocus([id]);
    set(without(current(), id));
  },
  toggle(id: string, options: { focus?: boolean } = {}) {
    if (isVisible(current(), id)) toolWindows.hide(id);
    else toolWindows.show(id, options);
  },
  /** Aplica o lugar vindo de outra janela, mantendo abertas as janelas que já estavam abertas. */
  applyPlaces(places: StripePlaces) {
    const layout = current();
    if (samePlaces(placesOf(layout), places)) return;
    const windows = { ...places.windows };
    const homes = { ...places.homes };
    const screens = { ...places.screens };
    const visible: Record<Anchor, string | null> = { left: null, right: null, bottom: null };
    const floating: string[] = [];
    // A janela aberta antes continua aberta onde ela caiu no lugar novo.
    const open: string[] = [];
    for (const anchor of ANCHORS) {
      const id = layout.visible[anchor];
      if (id && !open.includes(id)) open.push(id);
    }
    for (const id of layout.floating) if (!open.includes(id)) open.push(id);
    const shownIds = open.filter((id) => windows[id]);
    const docked = shownIds.filter((id) => windows[id]!.mode === "docked");
    for (const id of shownIds) {
      if (windows[id]!.mode === "floating" && !floating.includes(id)) floating.push(id);
    }
    for (const anchor of ANCHORS) {
      const preferred = layout.visible[anchor];
      // Quem já estava aberto neste lado ganha a disputa; sem ele, vale a ordem das posições.
      const winner = docked.find((id) => id === preferred && windows[id]!.anchor === anchor)
        ?? docked.find((id) => windows[id]!.anchor === anchor);
      if (winner) visible[anchor] = winner;
    }
    const maximized = layout.maximized
      && windows[layout.maximized]?.mode === "docked"
      && Object.values(visible).includes(layout.maximized)
      ? layout.maximized
      : null;
    const next: Layout = { v: 1, windows, homes, screens, visible, floating, maximized, stashed: layout.stashed };
    const gone = open.filter((id) => !isVisible(next, id));
    if (gone.length > 0) rescueFocus(gone);
    set(next);
    for (const listener of arrivedListeners) listener(layout);
  },
  /** Avisa, com o layout de antes, que um lugar de outra janela foi aplicado: as telas de plugin abertas vão junto com os ícones. */
  onArrived(listener: (before: Layout) => void) {
    arrivedListeners.add(listener);
    return () => {
      arrivedListeners.delete(listener);
    };
  },
  /** Avisa depois de mover, trocar o modo ou restaurar o layout, só se o lugar mudou. */
  onPlaced(listener: (places: StripePlaces) => void) {
    placedListeners.add(listener);
    return () => {
      placedListeners.delete(listener);
    };
  },
  /** Ocupa a área da tela atual (ou volta para a posição dela). */
  setMaximized(id: string, maximized: boolean) {
    const layout = shown(current(), id);
    if (layout.windows[id]?.mode !== "docked") return;
    set({ ...layout, maximized: maximized ? id : layout.maximized === id ? null : layout.maximized });
  },
  /**
   * Muda de posição (e de ordem na faixa) uma janela ou uma tela de plugin (`plugin/tela`); encaixa se estava flutuando.
   * `stripe` são os outros botões que a faixa mostra ali, na ordem, e `index` conta sobre eles. As telas de plugin que
   * estão nela ganham lugar próprio.
   */
  move(id: string, anchor: Anchor, index?: number, stripe?: readonly string[]) {
    const layout = current();
    const window = layout.windows[id];
    const screen = id.includes("/");
    if (isPluginWindow(id) || (!window && !screen)) return;
    const visibleBefore = !screen && isVisible(layout, id);
    const base = screen ? layout : without(layout, id);
    const known = windowsAt(base, anchor).filter((other) => other !== id);
    const others = (stripe ?? known).filter((other) => other !== id);
    const at = Math.max(0, Math.min(index ?? others.length, others.length));
    const ordered = [...others.slice(0, at), id, ...others.slice(at)];
    // O que a faixa não mostra agora (janela desligada, plugin parado) segue depois de quem já vinha antes dele.
    known.forEach((other, i) => {
      if (!ordered.includes(other)) ordered.splice(i === 0 ? 0 : ordered.indexOf(known[i - 1]!) + 1, 0, other);
    });
    const windows = { ...base.windows };
    const homes = { ...base.homes };
    const screens = { ...base.screens };
    if (window) windows[id] = { ...window, anchor, mode: "docked" };
    ordered.forEach((other, order) => {
      if (isHome(other)) homes[other] = { anchor, order };
      else if (windows[other]) windows[other] = { ...windows[other], order };
      else screens[other] = { anchor, order };
    });
    const next = { ...base, windows, homes, screens };
    const applied = visibleBefore ? shown(next, id) : next;
    set(applied);
    notifyPlaced(layout, applied);
  },
  setMode(id: string, mode: Mode) {
    const layout = current();
    const window = layout.windows[id];
    if (!window || (mode === "floating" && !specOf(id)?.floating)) return;
    const visibleBefore = isVisible(layout, id);
    const next = { ...without(layout, id), windows: { ...layout.windows, [id]: { ...window, mode } } };
    const applied = visibleBefore ? shown(next, id) : next;
    set(applied);
    notifyPlaced(layout, applied);
  },
  /** Esconde todas; de novo, traz de volta as que estavam abertas. */
  hideAll() {
    const layout = current();
    const open = ANCHORS.some((a) => layout.visible[a]) || layout.floating.length > 0;
    if (open) {
      rescueFocus([...Object.values(layout.visible).filter((id): id is string => !!id), ...layout.floating]);
      set({
        ...layout,
        visible: { left: null, right: null, bottom: null },
        floating: [],
        maximized: null,
        stashed: { visible: layout.visible, floating: layout.floating },
      });
    } else if (layout.stashed) {
      // Conferida com as posições de agora: uma janela movida (ou que mudou de modo) enquanto tudo estava escondido
      // não volta para a faixa antiga.
      const visible = readVisible(layout.stashed.visible, layout.windows, "docked");
      set({ ...layout, visible, floating: readFloating(layout.stashed.floating, layout.windows), stashed: null });
    }
  },
  reset() {
    const layout = current();
    const next = defaultLayout();
    set(next);
    notifyPlaced(layout, next);
  },
  /** Quem pediu foco ao abrir (consumido pela janela quando monta). */
  takeFocusRequest(id: string): boolean {
    if (focusRequest !== id) return false;
    focusRequest = null;
    return true;
  },
  /** Só para os testes: relê do armazenamento na próxima leitura. */
  reload() {
    state = null;
    focusRequest = null;
    listeners.forEach((listener) => listener());
  },
};
