import { useContext, useLayoutEffect, useRef, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { useActionHandler, useWheelShortcuts, type ActionContext } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { PaneZoomContext, usePaneZoom, zoomPane } from "@/lib/pane-zoom";
import { scaleOf } from "@/lib/scale";

/** A última área usada: pela paleta, ou com o foco fora de todas, o atalho vale para ela. */
let lastUsed: HTMLElement | null = null;

interface Anchor {
  el: Element;
  top: number;
  scroller: HTMLElement;
  atEnd: boolean;
}

/** O que está no meio da área (ou sob o ponteiro), para continuar no mesmo lugar depois de mudar o tamanho. */
function anchorAt(pane: HTMLElement, wheel?: WheelEvent): Anchor | null {
  const box = pane.getBoundingClientRect();
  const el = document.elementFromPoint?.(wheel?.clientX ?? box.left + box.width / 2, wheel?.clientY ?? box.top + box.height / 2);
  if (!el || !pane.contains(el)) return null;
  let scroller = el.parentElement;
  while (scroller && scroller !== pane && !(scroller.scrollHeight > scroller.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(scroller).overflowY))) {
    scroller = scroller.parentElement;
  }
  if (!scroller || scroller === pane) return null;
  return { el, scroller, top: el.getBoundingClientRect().top, atEnd: scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 2 };
}

/**
 * Uma tela ou janela com tamanho próprio: `Ctrl` + rodinha sobre ela, ou o teclado com o foco nela. O elemento é sempre o mesmo,
 * então mudar o tamanho (ou a aba) nunca remonta o conteúdo. Não ponha uma área dentro de outra. Diagramas, arquivos abertos e
 * terminais, que têm zoom ou medidas próprias, saem dele no CSS (`data-zoom-pane`, em `index.css`).
 */
export function ZoomPane({ id, main = false, className, children }: {
  /** `null`: sem zoom, como o Navegador, que desenha uma página de verdade por fora do CSS. */
  id: string | null;
  /** A área que responde quando nenhuma foi usada ainda. */
  main?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const pane = useRef<HTMLDivElement>(null);
  const zoom = usePaneZoom(id ?? "");
  const anchor = useRef<Anchor | null>(null);
  const mine = ({ wheel }: ActionContext) => {
    const el = pane.current;
    if (!el || !id) return false;
    if (wheel) return el.contains(wheel.target as Node);
    const focused = document.activeElement?.closest("[data-zoom-pane]");
    return (focused ?? (lastUsed?.isConnected ? lastUsed : document.querySelector("[data-zoom-pane=main]"))) === el;
  };
  const by = (steps: number) => (ctx: ActionContext) => {
    if (!id || !mine(ctx)) return false;
    anchor.current = anchorAt(pane.current!, ctx.wheel);
    zoomPane(id, steps);
  };
  useActionHandler(id && "view.zoomIn", by(1), undefined, undefined, mine);
  useActionHandler(id && "view.zoomOut", by(-1), undefined, undefined, mine);
  useActionHandler(id && "view.zoomReset", by(0), undefined, undefined, mine);
  useWheelShortcuts(pane, { on: id !== null });
  useLayoutEffect(() => {
    const kept = anchor.current;
    anchor.current = null;
    if (!kept?.el.isConnected) return;
    if (kept.atEnd) kept.scroller.scrollTop = kept.scroller.scrollHeight;
    else kept.scroller.scrollTop += (kept.el.getBoundingClientRect().top - kept.top) / scaleOf(kept.scroller);
  }, [zoom]);
  const use = () => { lastUsed = id ? pane.current : null; };
  return (
    <div ref={pane} data-zoom-pane={id ? (main ? "main" : "") : undefined} onFocusCapture={use} onPointerDownCapture={use}
      style={zoom === 100 || !id ? undefined : { zoom: zoom / 100, "--av-pane-zoom": zoom / 100 } as CSSProperties}
      className={cx("grid h-full min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]", className)}>
      <PaneZoomContext value={id}>{children}</PaneZoomContext>
    </div>
  );
}

/** A porcentagem, só quando não é 100%; o clique volta ao normal. Sem `id`, a da área em volta. */
export function PaneZoomButton({ id: given, className }: { id?: string | null; className?: string }) {
  const { t } = useTranslation();
  const around = useContext(PaneZoomContext);
  const id = given === undefined ? around : given;
  const zoom = usePaneZoom(id ?? "");
  if (!id || zoom === 100) return null;
  const label = t("zoom.back", { zoom });
  return (
    <Button aria-label={label} title={label} onClick={() => zoomPane(id, 0)} className={cx("h-7 shrink-0 px-2 text-xs tabular-nums", className)}>
      {zoom}%
    </Button>
  );
}
