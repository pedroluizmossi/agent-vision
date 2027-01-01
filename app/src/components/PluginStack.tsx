import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRightIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { createResizableController, Resizable, ResizableHandle, ResizablePanel } from "@ui-sdk/react/resizable";
import { layoutStorage } from "@/lib/layout";
import { usePaneZoom } from "@/lib/pane-zoom";
import { TOOL_WINDOWS } from "@/lib/tool-windows";
import type { PluginScreenEntry } from "./PluginWindows";
import { PaneZoomButton, ZoomPane } from "./ZoomPane";

/** A altura do cabeçalho, o que sobra de uma tela recolhida. */
const HEADER = "30px";
const panelId = (a: PluginScreenEntry) => `pw-${a.key.replace("/", "-")}`;

const zoomIdOf = (a: PluginScreenEntry) => (a.native_browser ? null : `plugin:${a.key}`);

/** Numa tela só, a porcentagem fica numa linha fina acima do corpo, e só fora de 100%; o corpo tem `key` e não remonta. */
function SingleZoomLine({ id }: { id: string | null }) {
  const zoom = usePaneZoom(id ?? "");
  if (!id || zoom === 100) return null;
  return (
    <div className="flex shrink-0 items-center justify-end pe-1 py-0.5">
      <PaneZoomButton id={id} className="h-6" />
    </div>
  );
}

/**
 * As telas de plugin abertas do mesmo lado, uma sobre a outra, com divisória. Cada uma fica sempre no mesmo lugar da árvore:
 * abrir, fechar ou recolher uma vizinha não remonta o iframe dela. Sozinha, não tem cabeçalho.
 */
export function PluginStack({ id, screens, hide, render }: {
  id: string;
  screens: PluginScreenEntry[];
  hide: (a: PluginScreenEntry) => void;
  render: (a: PluginScreenEntry) => ReactNode;
}) {
  const { t } = useTranslation();
  const [stack] = useState(createResizableController);
  const many = screens.length > 1;
  /** Volta ao tamanho de antes. Recolhida desde outra visita, esse tamanho se perdeu e ela abriria no mínimo: ganha a parte dela. */
  const expand = (a: PluginScreenEntry) => {
    stack.expand(panelId(a));
    const size = stack.getLayout()[screens.indexOf(a)] ?? 0;
    if (size < 60 / screens.length) stack.resize(panelId(a), 100 / screens.length);
  };
  // Uma tela fechada recolhida volta aberta: quem a pediu quer vê-la.
  const keys = screens.map((a) => a.key).join(",");
  const before = useRef(keys);
  useEffect(() => {
    const old = before.current.split(",");
    before.current = keys;
    if (many) for (const a of screens) if (!old.includes(a.key) && stack.isCollapsed(panelId(a))) expand(a);
  }, [keys]);
  return (
    <Resizable orientation="vertical" autoSaveId={`plugins-${id}`} storage={layoutStorage} controller={stack}
      aria-label={t(TOOL_WINDOWS.find((spec) => spec.id === id)!.title)} className="min-h-0 flex-1 rounded-none border-0">
      {screens.flatMap((a, index) => [
        index > 0 && <ResizableHandle key={`handle-${a.key}`} aria-label={t("toolWindow.resize", { title: a.label })} title={t("toolWindow.resizeHint")} />,
        <ResizablePanel key={a.key} id={panelId(a)} minSize={many ? "110px" : 0} collapsible={many} collapsedSize={HEADER}
          className="group/plugin flex min-h-0 min-w-0 flex-col overflow-hidden p-0"
          render={(props, { collapsed }) => (
            <div {...props}>
              {many && (
                <div className="border-line flex shrink-0 items-center border-b pe-1" style={{ height: HEADER }}>
                  <Button aria-expanded={!collapsed} aria-controls={`${panelId(a)}-body`} title={a.title}
                    onClick={() => (collapsed ? expand(a) : stack.collapse(panelId(a)))}
                    className="h-full min-w-0 flex-1 justify-start gap-1 border-transparent bg-transparent px-1.5 text-xs font-semibold shadow-none focus-visible:-outline-offset-2">
                    <ChevronRightIcon aria-hidden className={collapsed ? "size-3.5 shrink-0" : "size-3.5 shrink-0 rotate-90"} />
                    <span className="truncate">{a.label}</span>
                  </Button>
                  <PaneZoomButton id={zoomIdOf(a)} />
                  <Button aria-label={t("toolWindow.closeScreen", { title: a.label })} title={t("toolWindow.closeScreen", { title: a.label })}
                    onClick={() => hide(a)} className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none">
                    <XIcon aria-hidden className="size-3.5" />
                  </Button>
                </div>
              )}
              {!many && <SingleZoomLine id={zoomIdOf(a)} />}
              {/* Recolhida, segue montada, mas fora do foco e da leitura. */}
              <div key="body" id={`${panelId(a)}-body`} inert={many && collapsed} className="min-h-0 flex-1">
                <ZoomPane id={zoomIdOf(a)}>{render(a)}</ZoomPane>
              </div>
            </div>
          )} />,
      ])}
    </Resizable>
  );
}
