import { createPortal } from "react-dom";
import { PluginNavMenuItem } from "../PluginNav";
import { badgeText, PluginStripes, usePluginBadge, type PluginStripe } from "../PluginWindows";
import { Fragment, useContext, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BookOpenIcon, PuzzleIcon, ActivityIcon, ClipboardListIcon, FileDiffIcon, FolderTreeIcon, ServerIcon, SparklesIcon, PanelBottomIcon, type LucideIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { MenuItem } from "@ui-sdk/react/menu";
import { Resizable, ResizableHandle, ResizablePanel } from "@ui-sdk/react/resizable";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import { useActionKeysLabel } from "@/components/ActionKeys";
import { useMediaQuery } from "@/hooks/use-media-query";
import { awaitsUser, useAssistantMark } from "@/lib/assistant-news";
import { cx } from "@/lib/cx";
import { usePluginUnseen } from "@/lib/mcp-apps";
import { ongoingCount } from "@/api";
import { runAction } from "@/lib/actions";
import { useTaskCounts } from "@/lib/daemon";
import { isRunning, useJobs } from "@/lib/jobs";
import { useScope } from "@/lib/workspaces";
import { useUserSettings } from "@/lib/settings-context";
import { layoutStorage } from "@/lib/layout";
import { isUp, useServices } from "@/lib/services";
import { unseenCount, useWorkWatch } from "@/lib/work-watch";
import {
  PLUGIN_WINDOW,
  TOOL_WINDOWS,
  isVisible,
  toolWindows,
  useLayout,
  stripeAt,
  type Anchor,
  type Layout,
} from "@/lib/tool-windows";
import { ZoomPane } from "../ZoomPane";
import { StripeDragOverlay, useDraggedEntry, useDropIndex, useStripeDrag, type StripeItem } from "./StripeDrag";
import { ToolWindowContext, ToolWindowMenu } from "./ToolWindowMenu";

const PANEL = "grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0";

/** Ícone, rótulo do botão na faixa e a ação que alterna cada janela (mostra o atalho na dica). */
export const TOOL_WINDOW_UI: Record<string, { icon: LucideIcon; label: string; action: string }> = {
  projects: { icon: FolderTreeIcon, label: "sidebar.projects", action: "view.toggleSidebar" },
  console: { icon: PanelBottomIcon, label: "panel.consoleLabel", action: "view.togglePanel" },
  help: { icon: SparklesIcon, label: "help.open", action: "help.assistant" },
  services: { icon: ServerIcon, label: "services.title", action: "view.toggleServices" },
  workItems: { icon: ClipboardListIcon, label: "workItems.title", action: "view.toggleWorkItems" },
  activity: { icon: ActivityIcon, label: "activity.title", action: "view.toggleActivity" },
  plugins: { icon: PuzzleIcon, label: "plugins.window", action: "view.togglePluginWindow" },
  pluginsLeft: { icon: PuzzleIcon, label: "plugins.windowLeft", action: "view.togglePluginWindowLeft" },
  pluginsBottom: { icon: PuzzleIcon, label: "plugins.windowBottom", action: "view.togglePluginWindowBottom" },
  review: { icon: FileDiffIcon, label: "reviewQueue.title", action: "view.toggleReview" },
};

const specOf = (id: string) => TOOL_WINDOWS.find((spec) => spec.id === id)!;

const FOCUSABLE =
  "[data-autofocus], [role='tab'][aria-selected='true'], textarea:not([disabled]), input:not([disabled]), button:not([disabled]), [href], [tabindex]:not([tabindex='-1'])";

/** Leva o foco para dentro da janela; o conteúdo pode ainda estar carregando (`lazy`). */
function focusInside(el: HTMLElement) {
  const target = () => el.querySelector<HTMLElement>(FOCUSABLE);
  const found = target();
  if (found) {
    found.focus();
    return () => {};
  }
  const observer = new MutationObserver(() => {
    const next = target();
    if (!next) return;
    next.focus();
    observer.disconnect();
  });
  observer.observe(el, { childList: true, subtree: true });
  const stop = setTimeout(() => observer.disconnect(), 3000);
  return () => {
    clearTimeout(stop);
    observer.disconnect();
  };
}

/** O painel de baixo tem um tamanho por aba, o assistente só na conversa (ele flutua) e cada tela de plugin tem o zoom próprio no `PluginStack`: a janela delas não pode ter uma área dentro de outra. */
const OWN_ZOOM: ReadonlySet<string> = new Set(["console", "help", ...Object.values(PLUGIN_WINDOW)]);

function Frame({ id, floating = false, maximized = false, children }: {
  id: string;
  floating?: boolean;
  maximized?: boolean;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const layout = useLayout();
  // Pedido de foco ao abrir pelo teclado; também quando a janela já estava montada.
  useEffect(() => {
    if (!ref.current || !toolWindows.takeFocusRequest(id)) return;
    return focusInside(ref.current);
  }, [id, layout]);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // O Esc que cancela uma composição (IME) é dela.
    if (event.key !== "Escape" || event.nativeEvent.isComposing || event.defaultPrevented || event.shiftKey) return;
    // Esc no terminal, no editor, em menus e diálogos é deles.
    const target = event.target as Element;
    if (target.closest(".xterm, .monaco-editor, [role='dialog'], [role='alertdialog'], [role='menu'], [role='listbox']")) return;
    // No campo de uma conversa trabalhando, o Esc para o turno (`conversation.stop`).
    if (target.closest("[data-conversation-stop]")) return;
    event.preventDefault();
    if (floating) toolWindows.hide(id);
    else document.querySelector<HTMLElement>("[data-workbench-main]")?.focus();
  };
  return (
    <div
      ref={ref}
      data-tool-window={id}
      data-scope={`tool:${id}`}
      onKeyDown={onKeyDown}
      className={floating ? "contents" : cx(PANEL, "h-full")}
    >
      <ToolWindowContext value={{ id, floating, maximized }}>
        {OWN_ZOOM.has(id) ? children : <ZoomPane id={`tool:${id}`}>{children}</ZoomPane>}
      </ToolWindowContext>
    </div>
  );
}

function useBadgeCount(id: string) {
  // A janela Revisão mostra os chats sempre; o selo conta o que ela lista.
  const { countSubtasks } = useUserSettings();
  const counts = useTaskCounts({ countSubtasks, countChats: true }).data;
  const watch = useWorkWatch(id === "workItems").data;
  const services = useServices(id === "services").data;
  const scope = useScope();
  const jobs = useJobs().data;
  const inScope = useTaskCounts(undefined, scope.param).data;
  if (id === "activity") return ongoingCount(inScope) + (jobs?.filter(isRunning).length ?? 0);
  if (id === "services") return services?.filter((service) => isUp(service.status)).length ?? 0;
  if (id === "workItems") return unseenCount(watch);
  return id === "review" ? (counts?.review ?? 0) + (counts?.blocked ?? 0) : 0;
}

const BADGE_LABEL: Record<string, string> = {
  review: "reviewQueue.pending",
  services: "live.services",
  activity: "activity.running",
  workItems: "workWatch.freshCount",
};

type StripeItems = { current: Map<string, StripeItem> };

function StripeButton({ id, layout, anchor, plugin, items }: { plugin?: PluginStripe; id: string; layout: Layout; anchor: Anchor; items: StripeItems }) {
  const { t } = useTranslation();
  const ui = TOOL_WINDOW_UI[id];
  const keys = useActionKeysLabel(ui?.action ?? "");
  const own = useBadgeCount(id);
  const unseen = usePluginUnseen(plugin?.key.split("/")[0]);
  const mark = useAssistantMark(id === "help");
  const fromPlugin = usePluginBadge(plugin?.badge ? plugin.key : undefined);
  const count = plugin ? fromPlugin : own;
  const dragged = useDraggedEntry();
  const entry = plugin?.key ?? id;
  const key = plugin ? `${id}/${plugin.key}` : id;
  // Quem arrasta lê daqui o que o botão mostra; só importa no instante em que ele é pego.
  useEffect(() => {
    if (!ui) return;
    const map = items.current;
    map.set(key, {
      id,
      entry,
      label: plugin?.nav.label ?? t(ui.label),
      icon: plugin?.icon ?? ui.icon,
      show: plugin?.show ?? (() => toolWindows.show(id, { focus: true })),
      join: plugin?.join,
      place: plugin?.place,
      nav: plugin?.nav,
    });
    return () => void map.delete(key);
  });
  if (!ui) return null;
  const Icon = plugin?.icon ?? ui.icon;
  const label = plugin ? (unseen && count === 0 ? t("plugins.mcpApp.unseen", { plugin: plugin.label }) : count > 0 ? `${plugin.label}: ${badgeText(count)}` : plugin.label) : mark ? t(`help.mark.${mark}`) : count > 0 ? `${t(ui.label)}: ${t(BADGE_LABEL[id], { count })}` : t(ui.label);
  const visible = isVisible(layout, id) && (!plugin || plugin.selected);
  const restore = id === "console" && layout.maximized === id;
  const hint = id !== "console" ? label : restore ? t("panel.restoreHint") : visible ? t("panel.hide") : t("panel.openHint");
  return (
    <ToolWindowMenu id={id} place={plugin?.place} extra={plugin && <>
      {/* O mesmo que arrastar para cima da janela, para o teclado e o toque. */}
      {plugin.join && <MenuItem onSelect={plugin.join}>{t("toolWindow.join")}</MenuItem>}
      <PluginNavMenuItem item={plugin.nav} />
    </>}>
      <Tooltip delay={300}>
        <TooltipTrigger
          render={
            <Button
              data-stripe-button={entry}
              data-stripe-key={key}
              data-dragging={dragged === entry ? "" : undefined}
              aria-label={label}
              aria-pressed={visible}
              onClick={() => {
                if (restore) toolWindows.setMaximized(id, false);
                else if (plugin) (visible ? plugin.hide : plugin.show)();
                else toolWindows.toggle(id, { focus: true });
              }}
              className="text-fg hover:bg-muted focus-visible:outline-ring aria-pressed:border-primary aria-pressed:bg-muted aria-pressed:text-primary relative size-8 border-transparent bg-transparent p-0 shadow-none focus-visible:outline-2 data-dragging:cursor-grabbing data-dragging:opacity-40"
            />
          }
        >
          <Icon aria-hidden className="size-[18px]" />
          {count > 0 && (
            // O que só está rodando não pede ação: a contagem fica neutra.
            <span aria-hidden className={cx("rounded-pill absolute -end-0.5 -top-0.5 min-w-4 px-1 text-center text-[0.625rem] leading-4 tabular-nums",
              id === "activity" ? "bg-muted text-running" : "bg-primary text-primary-fg")}>
              {badgeText(count)}
            </span>
          )}
          {(mark || (unseen && count === 0)) && (
            <span aria-hidden data-unseen={mark ?? ""}
              className={cx("rounded-pill absolute end-0.5 top-0.5 size-2", mark && awaitsUser(mark) ? "bg-waiting" : "bg-primary")} />
          )}
        </TooltipTrigger>
        {/* No arraste, o rótulo já vai junto do ponteiro. */}
        {dragged === null && (
          <TooltipContent sideOffset={8} side={anchor === "right" ? "left" : "right"}>
            {keys && !restore ? `${hint} (${keys})` : hint}
          </TooltipContent>
        )}
      </Tooltip>
    </ToolWindowMenu>
  );
}

/** A linha que mostra entre quais botões o arrastado vai cair. Não ocupa espaço: as medidas do arraste continuam valendo. */
const DropLine = () => (
  <div aria-hidden data-drop-line="" className="relative -my-0.5 h-0 w-full">
    <span className="bg-primary rounded-pill absolute inset-x-0.5 -top-px h-[3px]" />
  </div>
);

/** Um grupo de botões de uma posição. */
function StripeGroup({ anchor, available, layout, items, className }: {
  items: StripeItems;
  anchor: Anchor;
  available: readonly string[];
  layout: Layout;
  className?: string;
}) {
  const { t } = useTranslation();
  const dragged = useDraggedEntry();
  const dropIndex = useDropIndex(anchor);
  const plugins = useContext(PluginStripes);
  const ids = stripeAt(layout, anchor, available, plugins);
  // O arrastado não conta na ordem: a linha fica antes do botão que hoje está na posição dele.
  const others = ids.filter((id) => id !== dragged);
  return (
    <div
      role="group"
      aria-label={t(`toolWindow.stripe.${anchor}`)}
      data-stripe-group={anchor}
      data-over={dropIndex !== null ? "" : undefined}
      className={cx(
        "flex min-h-10 flex-col items-center gap-1 rounded-md p-0.5",
        "data-over:bg-primary/10",
        className,
      )}
    >
      {ids.map((id) => {
        const plugin = plugins.find((p) => p.key === id);
        return (
          <Fragment key={id}>
            {dropIndex !== null && others[dropIndex] === id && <DropLine />}
            <StripeButton plugin={plugin} id={plugin?.window ?? id} layout={layout} anchor={anchor} items={items} />
          </Fragment>
        );
      })}
      {dropIndex !== null && dropIndex >= others.length && <DropLine />}
    </div>
  );
}

/** A documentação do app, no pé da faixa: abre um diálogo, não uma janela, então não se arrasta. */
function DocsStripeButton() {
  const { t } = useTranslation();
  const label = t("docs.title");
  return (
    <Tooltip delay={300}>
      <TooltipTrigger
        render={<Button aria-label={label} onClick={() => runAction("help.docs", undefined, "button")}
          className="text-muted-fg hover:text-fg hover:bg-muted focus-visible:outline-ring mt-auto size-8 border-transparent bg-transparent p-0 shadow-none focus-visible:outline-2" />}
      >
        <BookOpenIcon aria-hidden className="size-[18px]" />
      </TooltipTrigger>
      <TooltipContent sideOffset={8} side="left">{label}</TooltipContent>
    </Tooltip>
  );
}

function Stripe({ side, available, layout }: { side: "left" | "right"; available: readonly string[]; layout: Layout }) {
  const { t } = useTranslation();
  const items: StripeItems = useRef(new Map());
  const drag = useStripeDrag(items);
  return (
    <div
      aria-label={t(`toolWindow.stripes.${side}`)}
      role="group"
      data-stripe={side}
      {...drag.props}
      className={cx(
        "border-line bg-bg flex w-10 shrink-0 flex-col items-center gap-2 py-1.5",
        side === "left" ? "border-e" : "border-s",
      )}
    >
      {side === "left" ? (
        <>
          <StripeGroup anchor="left" available={available} layout={layout} items={items} />
          <StripeGroup anchor="bottom" available={available} layout={layout} items={items} className="mt-auto" />
        </>
      ) : (
        <>
          <StripeGroup anchor="right" available={available} layout={layout} items={items} />
          <DocsStripeButton />
        </>
      )}
    </div>
  );
}

/**
 * Área de trabalho do app: a tela atual no centro e as janelas de ferramentas em volta, com as
 * faixas de botões nas bordas. A tela atual fica sempre no mesmo lugar da árvore: abrir, fechar,
 * mover ou ocupar a tela com uma janela nunca a remonta.
 */
export function Workbench({ contents, available, stripes, split, children }: {
  contents: Record<string, ReactNode>;
  available: readonly string[];
  stripes: boolean;
  split?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const layout = useLayout();
  const wide = useMediaQuery("(min-width: 720px)");
  const usable = (id: string | null) => (id && available.includes(id) ? id : null);
  const maximized = usable(layout.maximized);
  const docked = (anchor: Anchor) => {
    const id = usable(layout.visible[anchor]);
    return id && id !== maximized ? id : null;
  };
  const left = docked("left");
  const right = docked("right");
  const bottom = docked("bottom");
  // O console troca de posição sem remontar o terminal nem perder o rascunho do chat.
  const [consoleHost] = useState(() => {
    const host = document.createElement("div");
    host.className = "contents";
    return host;
  });
  const frame = (id: string) => id === "console" ? (
    <div className="contents" ref={(slot) => {
      if (slot && consoleHost.parentNode !== slot) slot.append(consoleHost);
    }} />
  ) : <Frame id={id} maximized={id === maximized}>{contents[id]}</Frame>;
  const sidePanel = (id: string) => {
    const spec = specOf(id);
    return (
      <ResizablePanel
        key={`tw-${id}`}
        id={`tw-${id}`}
        defaultSize={wide ? `${spec.size}px` : 35}
        minSize={wide ? `${spec.minSize}px` : 15}
        maxSize={wide ? "60%" : 70}
        className={PANEL}
      >
        {frame(id)}
      </ResizablePanel>
    );
  };
  const handle = (id: string) => (
    <ResizableHandle
      key={`handle-${id}`}
      aria-label={t("toolWindow.resize", { title: t(specOf(id).title) })}
      title={t("toolWindow.resizeHint")}
    />
  );

  return (
    <div className="av-workbench relative flex min-h-0 flex-1">
      {stripes && <Stripe side="left" available={available} layout={layout} />}
      <Resizable
        key={wide ? "wide" : "narrow"}
        orientation={wide ? "horizontal" : "vertical"}
        autoSaveId={wide ? "workbench" : "workbench-narrow"}
        storage={layoutStorage}
        aria-label={t("toolWindow.workbench")}
        className="min-h-0 min-w-0 flex-1 rounded-none border-0"
      >
        {left && sidePanel(left)}
        {left && handle(left)}
        <ResizablePanel key="center" id="center" minSize={wide ? "320px" : 25} className={PANEL}>
          <Resizable
            orientation="vertical"
            autoSaveId="workbench-bottom"
            storage={layoutStorage}
            aria-label={t("toolWindow.center")}
            className="min-h-0 rounded-none border-0"
          >
            <ResizablePanel key="main" id="main" minSize={20} className={PANEL}>
              <div
                hidden={!!maximized}
                inert={!!maximized}
                className={cx("flex h-full min-h-0 min-w-0", maximized && "hidden")}
              >
                <div
                  data-workbench-main=""
                  tabIndex={-1}
                  className={cx(PANEL, "h-full min-w-0 flex-1 outline-none")}
                >
                  {children}
                </div>
                {wide && split}
              </div>
              {maximized && frame(maximized)}
            </ResizablePanel>
            {bottom && handle(bottom)}
            {bottom && (
              <ResizablePanel
                key={`tw-${bottom}`}
                id={`tw-${bottom}`}
                defaultSize={`${specOf(bottom).size}px`}
                minSize={`${specOf(bottom).minSize}px`}
                maxSize="85%"
                className="min-h-0 min-w-0 p-0"
              >
                {frame(bottom)}
              </ResizablePanel>
            )}
          </Resizable>
        </ResizablePanel>
        {right && handle(right)}
        {right && sidePanel(right)}
      </Resizable>
      {stripes && <Stripe side="right" available={available} layout={layout} />}
      {stripes && <StripeDragOverlay />}
      {available.includes("console") && isVisible(layout, "console") && createPortal(
        <Frame id="console" maximized={maximized === "console"}>{contents.console}</Frame>,
        consoleHost,
      )}
      {layout.floating.filter((id) => available.includes(id)).map((id) => (
        <Frame key={id} id={id} floating>{contents[id]}</Frame>
      ))}
    </div>
  );
}
