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
  { id: "review", title: "reviewQueue.title", anchor: "right", size: 360, minSize: 280, visible: false },
];

export interface ToolWindowState {
  anchor: Anchor;
  order: number;
  mode: Mode;
}

export interface Layout {
  v: 1;
  windows: Record<string, ToolWindowState>;
  /** A janela encaixada que aparece em cada posição. */
  visible: Record<Anchor, string | null>;
  /** Janelas flutuantes abertas. */
  floating: string[];
  /** Janela encaixada que ocupa a área da tela atual (que continua montada, escondida). */
  maximized: string | null;
  /** O que estava aberto antes de "esconder todas"; repetir o comando restaura. */
  stashed: { visible: Record<Anchor, string | null>; floating: string[] } | null;
}

export const LAYOUT_KEY = "av.layout.windows";
const LEGACY_PANEL_KEY = "av.layout.panel";

const specOf = (id: string) => TOOL_WINDOWS.find((spec) => spec.id === id);
const isAnchor = (value: unknown): value is Anchor => ANCHORS.includes(value as Anchor);
const isRecord = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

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
  return { v: 1, windows, visible, floating, maximized: null, stashed: null };
}

function readVisible(value: unknown, windows: Record<string, ToolWindowState>, mode: Mode): Record<Anchor, string | null> {
  const out: Record<Anchor, string | null> = { left: null, right: null, bottom: null };
  if (!isRecord(value)) return out;
  for (const anchor of ANCHORS) {
    const id = value[anchor];
    if (typeof id === "string" && windows[id]?.anchor === anchor && windows[id].mode === mode) out[anchor] = id;
  }
  return out;
}

const readFloating = (value: unknown, windows: Record<string, ToolWindowState>) =>
  (Array.isArray(value) ? value : []).filter(
    (id, i, list): id is string => typeof id === "string" && windows[id]?.mode === "floating" && list.indexOf(id) === i,
  );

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
  const visible = readVisible(raw.visible, windows, "docked");
  const floating = readFloating(raw.floating, windows);
  const maximized = typeof raw.maximized === "string" && Object.values(visible).includes(raw.maximized) ? raw.maximized : null;
  const stashed = isRecord(raw.stashed)
    ? { visible: readVisible(raw.stashed.visible, windows, "docked"), floating: readFloating(raw.stashed.floating, windows) }
    : null;
  return { v: 1, windows, visible, floating, maximized, stashed };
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

export function useLayout(): Layout {
  return useSyncExternalStore(subscribe, current);
}

export function isVisible(layout: Layout, id: string): boolean {
  return layout.floating.includes(id) || Object.values(layout.visible).includes(id);
}

/** Janelas de uma posição, na ordem das faixas. */
export function windowsAt(layout: Layout, anchor: Anchor, available?: readonly string[]): string[] {
  return Object.entries(layout.windows)
    .filter(([id, w]) => w.anchor === anchor && (!available || available.includes(id)))
    .sort(([, a], [, b]) => a.order - b.order)
    .map(([id]) => id);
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
  /** Ocupa a área da tela atual (ou volta para a posição dela). */
  setMaximized(id: string, maximized: boolean) {
    const layout = shown(current(), id);
    if (layout.windows[id]?.mode !== "docked") return;
    set({ ...layout, maximized: maximized ? id : layout.maximized === id ? null : layout.maximized });
  },
  /** Muda de posição (e de ordem na faixa); encaixa se estava flutuando. */
  move(id: string, anchor: Anchor, index?: number) {
    const layout = current();
    const window = layout.windows[id];
    if (!window) return;
    const visibleBefore = isVisible(layout, id);
    const base = without(layout, id);
    const others = windowsAt(base, anchor).filter((other) => other !== id);
    const at = Math.max(0, Math.min(index ?? others.length, others.length));
    const ordered = [...others.slice(0, at), id, ...others.slice(at)];
    const windows = { ...base.windows, [id]: { ...window, anchor, mode: "docked" as Mode } };
    ordered.forEach((other, order) => { windows[other] = { ...windows[other]!, order }; });
    const next = { ...base, windows };
    set(visibleBefore ? shown(next, id) : next);
  },
  setMode(id: string, mode: Mode) {
    const layout = current();
    const window = layout.windows[id];
    if (!window || (mode === "floating" && !specOf(id)?.floating)) return;
    const visibleBefore = isVisible(layout, id);
    const next = { ...without(layout, id), windows: { ...layout.windows, [id]: { ...window, mode } } };
    set(visibleBefore ? shown(next, id) : next);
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
    set(defaultLayout());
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
