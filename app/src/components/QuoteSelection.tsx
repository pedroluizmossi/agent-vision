import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { TextQuoteIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { useUserSettings } from "@/lib/settings-context";
import { useQuote } from "./PluginSurfaces";

const HEIGHT = 32;

/** **Citar** ao lado do trecho selecionado na conversa. Fica dentro do `MessageDraft`, que sabe pôr a citação no campo. */
export function QuoteSelection({ root, onQuoted }: { root: HTMLElement | null; onQuoted: () => void }) {
  const { t } = useTranslation();
  const quote = useQuote();
  const [picked, setPicked] = useState<{ text: string; top: number; left: number } | null>(null);
  const enabled = useUserSettings().quoteSelection && !!quote;
  useEffect(() => {
    if (!root || !enabled) return;
    let pressed = false;
    const read = () => {
      const selection = window.getSelection();
      const text = selection?.toString().trim();
      const messages = root.querySelector("ol");
      if (pressed || !selection?.rangeCount || !text || !messages?.contains(selection.anchorNode) || !messages.contains(selection.focusNode)) {
        setPicked(null);
        return;
      }
      const box = selection.getRangeAt(0).getBoundingClientRect();
      const area = root.getBoundingClientRect();
      setPicked({
        text,
        top: Math.min(Math.max(box.top - HEIGHT - 6, area.top + 4), area.bottom - HEIGHT - 4),
        left: Math.min(Math.max(box.left, area.left + 4), area.right - 100),
      });
    };
    const down = (event: PointerEvent) => {
      if (event.target instanceof Element && event.target.closest("[data-quote-selection]")) return;
      pressed = true;
      setPicked(null);
    };
    // A seleção só fica pronta depois do evento.
    const up = () => { pressed = false; requestAnimationFrame(read); };
    const hide = () => setPicked(null);
    document.addEventListener("selectionchange", read);
    document.addEventListener("pointerdown", down);
    document.addEventListener("pointerup", up);
    document.addEventListener("pointercancel", up);
    root.addEventListener("scroll", hide, { passive: true });
    return () => {
      document.removeEventListener("selectionchange", read);
      document.removeEventListener("pointerdown", down);
      document.removeEventListener("pointerup", up);
      document.removeEventListener("pointercancel", up);
      root.removeEventListener("scroll", hide);
    };
  }, [root, enabled]);
  if (!picked || !quote) return null;
  return createPortal(
    <Button
      data-quote-selection
      // O clique não pode desfazer a seleção antes de ela ser lida.
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => {
        quote(picked.text);
        window.getSelection()?.removeAllRanges();
        setPicked(null);
        onQuoted();
      }}
      style={{ top: picked.top, left: picked.left, height: HEIGHT }}
      className="bg-bg fixed z-20 px-2.5 py-0 text-xs shadow-lg"
    >
      <TextQuoteIcon aria-hidden className="size-3.5" /> {t("conversationNav.quote")}
    </Button>,
    document.body,
  );
}
