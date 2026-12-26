import { useEffect, useRef, useState } from "react";

/**
 * Põe em `--av-transcript-w`, na coluna da conversa, a largura da área que rola, para o campo segui-la. Só quando
 * arquivos ou editor dividem a coluna (`split`), e por CSS: sem estado React, arrastar as laterais não redesenha a
 * conversa nem os painéis a cada pixel.
 */
export function useTranscriptWidth(split: boolean) {
  const host = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    const column = host.current;
    if (!viewport || !split) {
      column?.style.removeProperty("--av-transcript-w");
      return;
    }
    const sync = (entries?: ResizeObserverEntry[]) => {
      const observed = entries?.[0]?.borderBoxSize?.[0]?.inlineSize ?? entries?.[0]?.contentRect?.width;
      const width = observed && observed > 0 ? observed : viewport.getBoundingClientRect().width;
      if (width > 0) host.current?.style.setProperty("--av-transcript-w", `${width}px`);
    };
    sync();
    const observer = new ResizeObserver((entries) => sync(entries));
    observer.observe(viewport);
    return () => {
      observer.disconnect();
      column?.style.removeProperty("--av-transcript-w");
    };
  }, [viewport, split]);
  return { host, setViewport };
}
