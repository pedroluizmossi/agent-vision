import { useEffect, useState } from "react";
import { Tooltip, TooltipContent } from "@ui-sdk/react/tooltip";

/** Uma dica compartilhada para os títulos HTML, inclusive em menus e diálogos fora da raiz. */
export function TitleTooltip() {
  const [tip, setTip] = useState<{ anchor: HTMLElement; title: string } | null>(null);

  useEffect(() => {
    let active: HTMLElement | null = null;
    let title = "";
    let timer: number | undefined;

    function clear() {
      if (!active) return;
      window.clearTimeout(timer);
      setTip(null);
      // O React pode ter trocado ou removido o título enquanto a dica estava aberta.
      if (active.getAttribute("title") === "") active.title = title;
      active = null;
    }

    function enter(event: PointerEvent) {
      if (event.pointerType === "touch" || event.buttons || !(event.target instanceof Element)) return;
      const target = event.target.closest("[title]");
      if (target === active) return;
      clear();
      if (!(target instanceof HTMLElement) || !target.title || target.closest(".monaco-editor, .xterm")) return;
      active = target;
      title = target.title;
      timer = window.setTimeout(() => {
        if (!target.isConnected || target.title !== title) return;
        // Suprime a segunda dica, desenhada pelo sistema operacional.
        target.title = "";
        setTip({ anchor: target, title });
      }, 300);
    }

    function leave(event: PointerEvent) {
      if (active && (!(event.relatedTarget instanceof Node) || !active.contains(event.relatedTarget))) clear();
    }

    const events = new AbortController();
    const options = { capture: true, signal: events.signal };
    document.addEventListener("pointerover", enter, options);
    document.addEventListener("pointerout", leave, options);
    document.addEventListener("pointerdown", clear, options);
    document.addEventListener("scroll", clear, options);
    window.addEventListener("blur", clear, { signal: events.signal });
    return () => {
      events.abort();
      clear();
    };
  }, []);

  if (!tip) return null;
  return (
    <Tooltip defaultOpen>
      <TooltipContent anchor={tip.anchor} sideOffset={6} className="pointer-events-none whitespace-pre-line">
        {tip.title}
      </TooltipContent>
    </Tooltip>
  );
}
