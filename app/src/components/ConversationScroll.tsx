import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import { ArrowDownIcon } from "lucide-react";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
  type ScrollAreaController,
} from "@ui-sdk/react/scroll-area";
import { pointerFocusProps } from "@/lib/pointer-focus";

/** A coluna que rola nas telas de conversa: abre no fim, acompanha quem está nele e oferece voltar. */
export function ConversationScroll({ viewportRef, onScroll, controller, overlay, children }: {
  viewportRef: Ref<HTMLDivElement>;
  onScroll: (el: HTMLElement) => void;
  /** Leva ao fim de fora daqui, como ao enviar uma mensagem (`useScrollToEnd`). */
  controller?: ScrollAreaController;
  /** O que fica parado por cima da conversa (`ConversationNavigator`). */
  overlay?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <ScrollArea stickToEnd controller={controller} aria-label={t("task.view.conversation")} className="group/scroll relative min-h-0 min-w-0 flex-1 rounded-none border-0">
      {/* Rola pelo teclado (é parada de tabulação); o clique não mostra o anel de foco (ver index.css). */}
      <ScrollAreaViewport
        ref={viewportRef}
        onScroll={(e) => onScroll(e.currentTarget)}
        className="h-full overscroll-y-contain"
        {...pointerFocusProps}
      >
        <ScrollAreaContent className="mx-auto flex max-w-4xl flex-col gap-4 px-4 py-5 md:px-8">
          <h2 className="sr-only">{t("task.view.conversation")}</h2>
          {children}
        </ScrollAreaContent>
      </ScrollAreaViewport>
      {overlay}
      <ScrollAreaScrollbar>
        <ScrollAreaThumb />
      </ScrollAreaScrollbar>
      {/* Com novidade abaixo, o aviso dela (`NewMessagesButton`) fica no lugar deste botão. */}
      <ScrollAreaScrollToEnd
        aria-label={t("task.scrollToEnd")}
        className="bg-bg absolute right-6 bottom-4 transition-opacity not-data-visible:pointer-events-none not-data-visible:opacity-0 group-has-[[data-news=below]]/scroll:hidden"
      >
        <ArrowDownIcon aria-hidden />
      </ScrollAreaScrollToEnd>
    </ScrollArea>
  );
}
