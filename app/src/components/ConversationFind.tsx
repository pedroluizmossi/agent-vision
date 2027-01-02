import type { Origin } from "@/lib/origin";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, ChevronUpIcon, SearchIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { findRanges } from "@/lib/conversation-index";

const button = "text-muted-fg size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none";

/** Marca `query` nas mensagens encontradas. Sem a API de realce no navegador, a busca só leva até a mensagem. */
export function useFindHighlight(root: HTMLElement | null, query: string, found: readonly string[], current: string | undefined) {
  const key = found.join("\n");
  useEffect(() => {
    if (!root || !key || typeof Highlight === "undefined" || !CSS.highlights) return;
    const ids = new Set(key.split("\n"));
    let frame = 0;
    const paint = () => {
      frame = 0;
      const all = new Highlight();
      const here = new Highlight();
      here.priority = 1;
      for (const row of root.querySelectorAll<HTMLElement>("li[data-message]")) {
        const id = row.dataset.message!;
        if (!ids.has(id)) continue;
        for (const range of findRanges(row, query)) (id === current ? here : all).add(range);
      }
      CSS.highlights.set("av-find", all);
      CSS.highlights.set("av-find-current", here);
    };
    paint();
    // Mensagens que entram ao rolar e a resposta que ainda está sendo escrita.
    const observer = new MutationObserver(() => { frame ||= requestAnimationFrame(paint); });
    observer.observe(root, { childList: true, subtree: true, characterData: true });
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      CSS.highlights.delete("av-find");
      CSS.highlights.delete("av-find-current");
    };
  }, [root, query, key, current]);
}

export function ConversationFind({ query, onQuery, at, total, onStep, onClose, focus, origin }: {
  query: string;
  onQuery: (query: string) => void;
  /** Posição da mensagem atual entre as encontradas, a partir de 0. */
  at: number;
  total: number;
  onStep: (by: 1 | -1) => void;
  onClose: () => void;
  /** Muda a cada pedido de busca: o campo volta a ter o foco. */
  focus: number;
  /** O filtro do índice, que também recorta a busca. */
  origin?: Origin;
}) {
  const { t } = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => { input.current?.select(); input.current?.focus(); }, [focus]);
  const asked = query.trim() !== "";
  return (
    <div role="search" aria-label={t("conversationNav.find")}
      className="border-line bg-bg pointer-events-auto absolute end-4 top-3 flex w-[min(26rem,calc(100%-2rem))] items-center gap-1 rounded-lg border p-1 ps-2.5 shadow-lg">
      <SearchIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
      <Input
        ref={input}
        value={query}
        aria-label={t("conversationNav.find")}
        placeholder={t("conversationNav.findPlaceholder")}
        onChange={(event) => onQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") { event.preventDefault(); onStep(event.shiftKey ? -1 : 1); }
          if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); onClose(); }
        }}
        className="h-7 min-w-0 flex-1 border-0 bg-transparent px-1 text-sm shadow-none outline-none focus-visible:outline-none"
      />
      {origin && <span className="text-muted-fg max-w-24 truncate text-xs" title={`${t("origin.label")}: ${t(`origin.${origin}`)}`}>{t(`origin.${origin}`)}</span>}
      <span role="status" className="text-muted-fg shrink-0 text-xs tabular-nums">
        {asked && (total > 0 ? <>
          <span aria-hidden>{t("conversationNav.findCount", { at: at + 1, total })}</span>
          <span className="sr-only">{t("conversationNav.findCountLabel", { at: at + 1, total })}</span>
        </> : t("conversationNav.findNone"))}
      </span>
      <Button aria-label={t("conversationNav.findPrevious")} title={t("conversationNav.findPrevious")} disabled={!total} onClick={() => onStep(-1)} className={button}>
        <ChevronUpIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("conversationNav.findNext")} title={t("conversationNav.findNext")} disabled={!total} onClick={() => onStep(1)} className={button}>
        <ChevronDownIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("conversationNav.findClose")} title={t("conversationNav.findClose")} onClick={onClose} className={button}>
        <XIcon aria-hidden className="size-4" />
      </Button>
    </div>
  );
}
