import { runAction } from "@/lib/actions";
import { panelDocs } from "@/lib/documentation";
import { createContext, useContext, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { EllipsisVerticalIcon } from "lucide-react";
import { Menu, MenuContextTrigger, MenuContent, MenuItem, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger } from "@ui-sdk/react/menu";
import type { PlaceScreen } from "../PluginWindows";
import { PaneZoomButton } from "../ZoomPane";
import { cx } from "@/lib/cx";
import { ANCHORS, TOOL_WINDOWS, isVisible, toolWindows, useLayout } from "@/lib/tool-windows";

export interface ToolWindowInfo {
  id: string;
  floating: boolean;
  maximized: boolean;
}

export const ToolWindowContext = createContext<ToolWindowInfo | null>(null);

/** Em que janela de ferramentas o componente está (e em que modo); `null` fora delas. */
export function useToolWindow(): ToolWindowInfo | null {
  return useContext(ToolWindowContext);
}

/**
 * Opções de uma janela de ferramentas: mudar de posição, ocupar a tela, flutuar e ocultar. Cada
 * janela põe este menu no próprio cabeçalho.
 */
export function ToolWindowMenu({ id: given, className, children, extra, place }: { /** Numa tela de plugin, muda só ela de lugar. */ place?: PlaceScreen; children?: ReactNode; id?: string; className?: string; extra?: ReactNode }) {
  const { t } = useTranslation();
  const info = useToolWindow();
  const layout = useLayout();
  const id = given ?? info?.id;
  const spec = TOOL_WINDOWS.find((s) => s.id === id);
  const window = id ? layout.windows[id] : undefined;
  if (!id || !spec || !window) return children ?? null;
  const title = t(spec.title);
  const floating = window.mode === "floating";
  const maximized = layout.maximized === id;
  return <>
    {/* No cabeçalho da janela, e não no botão da faixa. */}
    {!children && <PaneZoomButton />}
    <Menu>
      <MenuContextTrigger className="contents" aria-label={t("toolWindow.options", { title })}>
        {children ?? <MenuTrigger
          aria-label={t("toolWindow.options", { title })}
          title={t("toolWindow.options", { title })}
          className={cx("text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none", className)}
        >
          <EllipsisVerticalIcon aria-hidden className="size-4" />
        </MenuTrigger>}
      </MenuContextTrigger>
      <MenuContent className="min-w-52">
        <MenuSub>
          <MenuSubTrigger>{t("toolWindow.moveTo")}</MenuSubTrigger>
          <MenuSubContent className="min-w-40">
            {ANCHORS.map((anchor) => (
              <MenuItem
                key={anchor}
                onSelect={() => (place ?? ((to) => toolWindows.move(id, to)))(anchor)} disabled={!floating && window.anchor === anchor}
              >
                {t(`toolWindow.anchor.${anchor}`)}
              </MenuItem>
            ))}
          </MenuSubContent>
        </MenuSub>
        {!floating && (
          <MenuItem onSelect={() => toolWindows.setMaximized(id, !maximized)}>
            {t(maximized ? "toolWindow.restore" : "toolWindow.maximize")}
          </MenuItem>
        )}
        {spec.floating && (
          <MenuItem onSelect={() => toolWindows.setMode(id, floating ? "docked" : "floating")}>
            {t(floating ? "toolWindow.dock" : "toolWindow.float")}
          </MenuItem>
        )}
        {extra}
        <MenuSeparator />
        {panelDocs[id] && (
          <MenuItem onSelect={() => runAction("help.docs", panelDocs[id], "menu")}>{t("docs.title")}</MenuItem>
        )}
        <MenuItem onSelect={() => toolWindows.hide(id)} disabled={!isVisible(layout, id)}>{t("toolWindow.hide")}</MenuItem>
      </MenuContent>
    </Menu>
  </>;
}
