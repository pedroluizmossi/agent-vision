import { useSyncExternalStore, type PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import type { LucideIcon } from "lucide-react";
import { overHeader, showPluginNavDrop, type PluginNavItem } from "../PluginNav";
import { DROP_PREVIEW, DragGhost } from "./DragGhost";
import { cx } from "@/lib/cx";
import { dropAt, type DropGeometry, type ToolWindowDrop } from "@/lib/tool-window-drop";
import { ANCHORS, TOOL_WINDOWS, toolWindows, windowsAt, type Anchor } from "@/lib/tool-windows";
import { usePointerDrag, type DragPoint } from "@/lib/use-pointer-drag";

/**
 * O arraste dos botões das faixas: muda a janela de ferramentas de posição e de ordem. Onde ela cai está em
 * `lib/tool-window-drop.ts`. O estado vive fora do React do `Workbench`: mover o ponteiro redesenha só o que mostra o
 * arraste, e não a tela atual.
 */
export interface StripeItem {
  id: string;
  label: string;
  icon: LucideIcon;
  /** Abre a janela; um plugin escolhe também a tela dele. */
  show: () => void;
  /** A tela de um plugin também pode ir para o menu do topo. */
  nav?: PluginNavItem;
}

interface Dragging {
  item: StripeItem;
  x: number;
  y: number;
  drop: ToolWindowDrop | null;
  /** Vai para o menu do topo, se solto agora. */
  top: boolean;
}

let dragging: Dragging | null = null;
let geometry: (DropGeometry & { ids: Record<Anchor, string[]> }) | null = null;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
function set(next: Dragging | null) {
  dragging = next;
  listeners.forEach((listener) => listener());
}

/** O id da janela arrastada, para o botão dela esmaecer. */
export const useDraggedId = () => useSyncExternalStore(subscribe, () => dragging?.item.id ?? null);

/** Neste grupo, a ordem em que a janela cairia (`null`: não é aqui). */
export const useDropIndex = (anchor: Anchor) =>
  useSyncExternalStore(subscribe, () => (dragging?.drop?.anchor === anchor ? dragging.drop.index : null));

/** As medidas valem para o arraste inteiro: nada nas faixas muda de lugar enquanto ele dura. */
function measure(workbench: HTMLElement, id: string): typeof geometry {
  const stripe = (side: string) => workbench.querySelector<HTMLElement>(`[data-stripe="${side}"]`)?.getBoundingClientRect();
  const group = (anchor: Anchor) => workbench.querySelector<HTMLElement>(`[data-stripe-group="${anchor}"]`);
  const left = stripe("left");
  const right = stripe("right");
  if (!left || !right) return null;
  const ids: Record<Anchor, string[]> = { left: [], right: [], bottom: [] };
  const middles: Record<Anchor, number[]> = { left: [], right: [], bottom: [] };
  for (const anchor of ANCHORS) {
    // Os plugins têm um botão por tela e uma janela só: contam como um.
    const spans = new Map<string, { top: number; bottom: number }>();
    for (const button of group(anchor)?.querySelectorAll<HTMLElement>("[data-stripe-button]") ?? []) {
      const key = button.dataset.stripeButton!;
      if (key === id) continue;
      const box = button.getBoundingClientRect();
      spans.set(key, { top: spans.get(key)?.top ?? box.top, bottom: box.bottom });
    }
    ids[anchor] = [...spans.keys()];
    middles[anchor] = [...spans.values()].map((span) => (span.top + span.bottom) / 2);
  }
  return {
    area: workbench.getBoundingClientRect(),
    leftStripe: left.right,
    rightStripe: right.left,
    middles,
    ids,
    split: ((group("left")?.getBoundingClientRect().bottom ?? left.top) + (group("bottom")?.getBoundingClientRect().top ?? left.bottom)) / 2,
  };
}

/** Os eventos de uma faixa. `items` são os botões que ela mostra, pela chave de cada um. */
export function useStripeDrag(items: { current: Map<string, StripeItem> }) {
  const toTop = (item: StripeItem, point: DragPoint) => !!item.nav && !item.nav.onTop && overHeader(point);
  const at = (item: StripeItem, point: DragPoint) => {
    const { x, y } = point;
    const top = toTop(item, point);
    showPluginNavDrop(top ? point : null);
    set({ item, x, y, top, drop: top ? null : geometry && dropAt(x, y, geometry) });
  };
  const clear = () => {
    geometry = null;
    showPluginNavDrop(null);
    set(null);
  };
  return usePointerDrag<StripeItem>({
    grab: (event: PointerEvent<HTMLElement>) => {
      const handle = (event.target as Element).closest<HTMLElement>("[data-stripe-key]");
      const item = handle && items.current.get(handle.dataset.stripeKey!);
      return item ? { handle, item } : null;
    },
    start: (item) => {
      const workbench = document.querySelector<HTMLElement>(".av-workbench");
      geometry = workbench && measure(workbench, item.id);
    },
    move: at,
    drop: (item, point) => {
      if (toTop(item, point)) {
        clear();
        return item.nav!.setOnTop(true);
      }
      const { x, y } = point;
      const drop = geometry && dropAt(x, y, geometry);
      const next = drop && drop.index !== null ? geometry!.ids[drop.anchor][drop.index] : undefined;
      clear();
      if (!drop) return;
      const layout = toolWindows.get();
      const window = layout.windows[item.id];
      // A faixa não mostra as janelas indisponíveis, mas a ordem guardada as conta.
      const index = next === undefined ? undefined : windowsAt(layout, drop.anchor).filter((id) => id !== item.id).indexOf(next);
      // Solta na tela, a janela aparece ali, como a prévia mostrou; na faixa, muda só o lugar do botão.
      if (drop.index !== null || window?.anchor !== drop.anchor || window.mode !== "docked") toolWindows.move(item.id, drop.anchor, index);
      if (drop.index === null) item.show();
    },
    cancel: clear,
  });
}

const PREVIEW: Record<Anchor, string> = {
  left: "inset-y-1 start-11",
  right: "inset-y-1 end-11",
  bottom: "inset-x-11 bottom-1",
};

/** O que se vê durante o arraste: o botão junto do ponteiro e, sobre a tela, o espaço que a janela vai ocupar. */
export function StripeDragOverlay() {
  const { t } = useTranslation();
  const state = useSyncExternalStore(subscribe, () => dragging);
  if (!state) return null;
  const { item: { icon: Icon, id, label }, drop, top, x, y } = state;
  const size = TOOL_WINDOWS.find((spec) => spec.id === id)?.size ?? 300;
  const name = top ? t("plugins.nav.dropOn") : drop && t(`toolWindow.anchor.${drop.anchor}`);
  return (
    <>
      {drop?.index === null && (
        <div
          aria-hidden
          data-drop-preview={drop.anchor}
          className={cx(DROP_PREVIEW, "absolute", PREVIEW[drop.anchor])}
          style={drop.anchor === "bottom" ? { height: `min(${size}px, 45%)` } : { width: `min(${size}px, 45%)` }}
        />
      )}
      <DragGhost icon={Icon} label={label} target={name} x={x} y={y} />
    </>
  );
}
