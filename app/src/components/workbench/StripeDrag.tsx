import { useSyncExternalStore, type PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import type { LucideIcon } from "lucide-react";
import { overHeader, showPluginNavDrop, type PluginNavItem } from "../PluginNav";
import type { PlaceScreen } from "../PluginWindows";
import { DROP_PREVIEW, DragGhost } from "./DragGhost";
import { cx } from "@/lib/cx";
import { dropAt, type DropGeometry, type ToolWindowDrop } from "@/lib/tool-window-drop";
import { ANCHORS, TOOL_WINDOWS, toolWindows, type Anchor } from "@/lib/tool-windows";
import { usePointerDrag, type DragPoint } from "@/lib/use-pointer-drag";

/**
 * O arraste dos botões das faixas: muda a janela de ferramentas de posição e de ordem. Onde ela cai está em
 * `lib/tool-window-drop.ts`. O estado vive fora do React do `Workbench`: mover o ponteiro redesenha só o que mostra o
 * arraste, e não a tela atual.
 */
export interface StripeItem {
  /** A janela que ele abre. */
  id: string;
  /** O botão em si: o id da janela ou, numa tela de plugin, a chave dela. */
  entry: string;
  label: string;
  icon: LucideIcon;
  /** Abre a janela; um plugin escolhe também a tela dele. */
  show: () => void;
  /** Junta a tela de um plugin às que já estão na janela aberta. */
  join?: () => void;
  /** Leva uma tela de plugin para outro lugar, sozinha; `open` a mostra lá. */
  place?: PlaceScreen;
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
  /** Divide a janela aberta com a tela que está lá, se solto agora. */
  join: boolean;
}

let dragging: Dragging | null = null;
let geometry: (DropGeometry & { ids: Record<Anchor, string[]>; own: DOMRect | null }) | null = null;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
function set(next: Dragging | null) {
  dragging = next;
  listeners.forEach((listener) => listener());
}

/** O botão arrastado (`entry`), para só ele esmaecer. */
export const useDraggedEntry = () => useSyncExternalStore(subscribe, () => dragging?.item.entry ?? null);

/** Neste grupo, a ordem em que a janela cairia (`null`: não é aqui). */
export const useDropIndex = (anchor: Anchor) =>
  useSyncExternalStore(subscribe, () => (dragging?.drop?.anchor === anchor ? dragging.drop.index : null));

/** As medidas valem para o arraste inteiro: nada nas faixas muda de lugar enquanto ele dura. */
function measure(workbench: HTMLElement, { id, entry }: StripeItem): typeof geometry {
  const stripe = (side: string) => workbench.querySelector<HTMLElement>(`[data-stripe="${side}"]`)?.getBoundingClientRect();
  const group = (anchor: Anchor) => workbench.querySelector<HTMLElement>(`[data-stripe-group="${anchor}"]`);
  const left = stripe("left");
  const right = stripe("right");
  if (!left || !right) return null;
  const ids: Record<Anchor, string[]> = { left: [], right: [], bottom: [] };
  const middles: Record<Anchor, number[]> = { left: [], right: [], bottom: [] };
  for (const anchor of ANCHORS) {
    for (const button of group(anchor)?.querySelectorAll<HTMLElement>("[data-stripe-button]") ?? []) {
      const key = button.dataset.stripeButton!;
      if (key === entry) continue;
      const box = button.getBoundingClientRect();
      ids[anchor].push(key);
      middles[anchor].push((box.top + box.bottom) / 2);
    }
  }
  return {
    area: workbench.getBoundingClientRect(),
    leftStripe: left.right,
    rightStripe: right.left,
    middles,
    ids,
    own: workbench.querySelector(`[data-tool-window="${id}"]`)?.getBoundingClientRect() ?? null,
    split: ((group("left")?.getBoundingClientRect().bottom ?? left.top) + (group("bottom")?.getBoundingClientRect().top ?? left.bottom)) / 2,
  };
}

/** Os eventos de uma faixa. `items` são os botões que ela mostra, pela chave de cada um. */
export function useStripeDrag(items: { current: Map<string, StripeItem> }) {
  const toTop = (item: StripeItem, point: DragPoint) => !!item.nav && !item.nav.onTop && overHeader(point);
  // Sobre a janela aberta, ou na borda da tela em que ela já está: é o mesmo alvo.
  const joins = (item: StripeItem, { x, y }: DragPoint, drop: ToolWindowDrop | null) => {
    const own = geometry?.own;
    if (!item.join || !own || (drop && drop.index !== null)) return false;
    return (x >= own.left && x <= own.right && y >= own.top && y <= own.bottom) || drop?.anchor === toolWindows.get().windows[item.id]?.anchor;
  };
  const at = (item: StripeItem, point: DragPoint) => {
    const { x, y } = point;
    const top = toTop(item, point);
    showPluginNavDrop(top ? point : null);
    const drop = top ? null : geometry && dropAt(x, y, geometry);
    const join = !top && joins(item, point, drop);
    set({ item, x, y, top, join, drop: join ? null : drop });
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
      geometry = workbench && measure(workbench, item);
    },
    move: at,
    drop: (item, point) => {
      if (toTop(item, point)) {
        clear();
        return item.nav!.setOnTop(true);
      }
      const { x, y } = point;
      const drop = geometry && dropAt(x, y, geometry);
      const join = joins(item, point, drop);
      const others = drop ? geometry!.ids[drop.anchor] : [];
      clear();
      if (join) return item.join!();
      if (!drop) return;
      const window = toolWindows.get().windows[item.id];
      const index = drop.index ?? undefined;
      // Solta na tela, a janela aparece ali, como a prévia mostrou; na faixa, muda só o lugar do botão.
      const moves = drop.index !== null || window?.anchor !== drop.anchor || window.mode !== "docked";
      if (moves && item.place) return item.place(drop.anchor, { index, stripe: others, open: drop.index === null });
      if (moves) toolWindows.move(item.id, drop.anchor, index, others);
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
  const { item: { icon: Icon, id, label }, drop, top, join, x, y } = state;
  const size = TOOL_WINDOWS.find((spec) => spec.id === id)?.size ?? 300;
  const name = top ? t("plugins.nav.dropOn") : join ? t("toolWindow.join") : drop && t(`toolWindow.anchor.${drop.anchor}`);
  const own = join ? geometry?.own : null;
  return (
    <>
      {/* Cobre os iframes dos plugins: o ponteiro sobre eles seria do iframe, e o arraste travaria na borda. */}
      <div aria-hidden data-drag-shield="" className="fixed inset-0 z-40" />
      {own && geometry && (
        <div aria-hidden data-drop-join="" className={cx(DROP_PREVIEW, "absolute")}
          style={{ left: own.left - geometry.area.left, top: own.top - geometry.area.top, width: own.width, height: own.height }} />
      )}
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
