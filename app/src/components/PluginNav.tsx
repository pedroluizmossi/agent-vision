// As telas de plugin no menu do topo: quais aparecem e como o usuário as põe ou tira de lá, arrastando ou pelo menu.
import { useSyncExternalStore, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { LucideIcon } from "lucide-react";
import { Menu, MenuContent, MenuContextTrigger, MenuItem } from "@ui-sdk/react/menu";
import { usePointerDrag, type DragPoint } from "@/lib/use-pointer-drag";
import { DragGhost } from "./workbench/DragGhost";

export interface PluginNavItem {
  label: string;
  icon: LucideIcon;
  onTop: boolean;
  setOnTop: (on: boolean) => void;
}

interface Dragging extends DragPoint {
  /** `null`: quem arrasta (a faixa das janelas) já desenha o rótulo junto do ponteiro. */
  item: PluginNavItem | null;
  /** O ponteiro está sobre o cabeçalho. */
  over: boolean;
}

// Fora do React da tela: mover o ponteiro redesenha só o menu do topo e o rótulo arrastado.
let dragging: Dragging | null = null;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
function set(next: Dragging | null) {
  if (next === dragging) return;
  dragging = next;
  listeners.forEach((listener) => listener());
}

/** O cabeçalho inteiro aceita a tela: a fila de ícones sozinha seria um alvo estreito. */
export function overHeader({ x, y }: { x: number; y: number }): boolean {
  const box = document.querySelector(".app-header")?.getBoundingClientRect();
  return !!box && x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
}

/** O arraste que vem de outro lugar (a faixa das janelas) avisa se está sobre o cabeçalho; `null` quando acaba. */
export const showPluginNavDrop = (point: DragPoint | null) => set(point && { ...point, item: null, over: true });

/** O menu do topo vai receber o que está sendo arrastado. */
export const usePluginNavDrop = () => useSyncExternalStore(subscribe, () => !!dragging?.over && !dragging.item?.onTop);

/** Os eventos de um grupo de links de plugin (`data-plugin-link`): soltar no cabeçalho põe no topo; de lá para fora, tira. */
export function usePluginNavDrag(find: (key: string) => PluginNavItem | undefined) {
  return usePointerDrag<PluginNavItem>({
    grab: (event) => {
      const handle = (event.target as Element).closest<HTMLElement>("[data-plugin-link]");
      const item = handle && find(handle.dataset.pluginLink!);
      return item ? { handle, item } : null;
    },
    start: (item, point) => set({ ...point, item, over: overHeader(point) }),
    move: (item, point) => set({ ...point, item, over: overHeader(point) }),
    drop: (item, point) => {
      set(null);
      if (overHeader(point) !== item.onTop) item.setOnTop(!item.onTop);
    },
    cancel: () => set(null),
  }).props;
}

/** O que se vê durante o arraste de um link: o rótulo junto do ponteiro e o que acontece ao soltar. */
export function PluginNavGhost() {
  const { t } = useTranslation();
  const state = useSyncExternalStore(subscribe, () => dragging);
  if (!state?.item) return null;
  const { item: { label, icon, onTop }, over, x, y } = state;
  return <DragGhost icon={icon} label={label} x={x} y={y} target={over === onTop ? null : t(onTop ? "plugins.nav.dropOff" : "plugins.nav.dropOn")} />;
}

/** A opção que faz o mesmo que arrastar, para o teclado e o toque. */
export function PluginNavMenuItem({ item: { onTop, setOnTop } }: { item: Pick<PluginNavItem, "onTop" | "setOnTop"> }) {
  const { t } = useTranslation();
  return <MenuItem onSelect={() => setOnTop(!onTop)}>{t(onTop ? "plugins.nav.remove" : "plugins.nav.add")}</MenuItem>;
}

export function PluginNavMenu({ item, children }: { item: PluginNavItem; children: ReactNode }) {
  return (
    <Menu>
      <MenuContextTrigger className="contents">{children}</MenuContextTrigger>
      <MenuContent className="min-w-44"><PluginNavMenuItem item={item} /></MenuContent>
    </Menu>
  );
}
