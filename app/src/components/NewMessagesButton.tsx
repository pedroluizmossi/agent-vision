// O aviso do que chegou com a pessoa fora da conversa: diz o que há e leva até lá. Só aparece quando poupa trabalho.
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { ArrowDownIcon, ArrowUpIcon, CircleHelpIcon, XCircleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { cx } from "@/lib/cx";
import type { IndexEntry } from "@/lib/conversation-index";
import { newReplies, SETTLE_MS, type NewPoint } from "@/lib/last-seen";
import { atEnd } from "@/lib/scroll-memory";
import { scrollToMessage } from "@/lib/transcript-reveal";

/** Quanto o aviso fica para quem volta e já está no fim da conversa. */
export const NOTICE_MS = 5000;
/** Rolar para baixo mais do que isto, em px, é seguir a leitura: o que ficou acima não interessa. */
const DOWN = 40;

type Side = "above" | "below" | "here";

const rowOf = (viewport: HTMLElement, id: string) =>
  [...viewport.querySelectorAll<HTMLElement>("li[data-message]")].find((row) => row.dataset.message === id);

function sideOf(viewport: HTMLElement, y: number | undefined): Side {
  // Fora do que está montado, a mensagem está antes do pedaço da conversa que a tela já tem.
  if (y === undefined) return "above";
  const area = viewport.getBoundingClientRect();
  return y < area.top ? "above" : y > area.bottom ? "below" : "here";
}

const lineRect = (row: ParentNode | undefined) => row?.querySelector("[data-new-messages]")?.getBoundingClientRect();

/** O fim da mensagem, onde ficam a pergunta em aberto e a falha. */
const endRect = (row: HTMLElement) => new DOMRect(0, row.getBoundingClientRect().bottom, 0, 0);

/** Onde estão a linha de novidade e a pendência em relação à tela; `null` enquanto não foi medido. */
function useSides(viewport: HTMLElement | null, point: NewPoint, pending: IndexEntry | undefined, dismiss: () => void) {
  const [sides, setSides] = useState<{ line: Side; pending: Side | null } | null>(null);
  // Vista a linha, ela não volta ao botão nesta visita, mesmo com uma pendência ainda à espera.
  const lineSeen = useRef<NewPoint>(undefined);
  const key = pending?.key;
  // A subtarefa abre ao lado: não tem lugar na rolagem.
  const target = pending && !pending.task ? pending.messages.at(-1) : undefined;
  useEffect(() => {
    if (!viewport) return;
    let ended = false;
    let far = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    /** O lado do que o botão mostra; `null` quando não resta nada a mostrar. */
    const measure = (): Side | null => {
      const y = (lineRect(viewport) ?? rowOf(viewport, point.id)?.getBoundingClientRect())?.top;
      const side = key === undefined ? null : target === undefined ? "above" : sideOf(viewport, rowOf(viewport, target)?.getBoundingClientRect().bottom);
      if (sideOf(viewport, y) === "here") lineSeen.current = point;
      const line = lineSeen.current === point ? "here" : sideOf(viewport, y);
      setSides((was) => (was?.line === line && was.pending === side ? was : { line, pending: side }));
      if (side && side !== "here") return side;
      return line === "here" ? null : line;
    };
    const left = () => viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight;
    const scroll = () => {
      const end = atEnd(viewport);
      const shown = measure();
      far = Math.max(far, left());
      // Quem já estava no fim continua nele quando a resposta cresce: aí quem tira o aviso é o tempo. A distância até o fim
      // não muda quando a conversa monta mensagens antigas em cima.
      const reached = end && !ended;
      const down = !end && shown !== "below" && far - left() > DOWN;
      if (shown === null || reached || down) { dismiss(); return; }
      if (!end) {
        clearTimeout(timer);
        timer = undefined;
      }
      ended = end;
    };
    const settle = setTimeout(() => {
      ended = atEnd(viewport);
      far = left();
      if (measure() === null) { dismiss(); return; }
      if (ended) timer = setTimeout(dismiss, NOTICE_MS);
      viewport.addEventListener("scroll", scroll, { passive: true });
    }, SETTLE_MS);
    return () => {
      clearTimeout(settle);
      clearTimeout(timer);
      viewport.removeEventListener("scroll", scroll);
    };
  }, [viewport, point, key, target, dismiss]);
  return sides;
}

export function NewMessagesButton({ viewport, messages, point, pending, dismiss, onSubtask, onReading }: {
  viewport: HTMLElement | null;
  messages: ReadonlyArray<UIMessage>;
  point: NewPoint;
  /** A pergunta em aberto ou a falha do trecho novo: vem antes do resto. */
  pending: IndexEntry | undefined;
  dismiss: () => void;
  onSubtask: (id: string) => void;
  onReading: (message: string) => void;
}) {
  const { t } = useTranslation();
  const sides = useSides(viewport, point, pending, dismiss);
  const first = pending && sides?.pending && sides.pending !== "here" ? pending : undefined;
  const side = first ? sides!.pending : sides?.line;
  const open = useCallback(() => {
    dismiss();
    if (!viewport) return;
    if (first?.task) { onSubtask(first.task.id); return; }
    // O botão some com o clique: o foco vai para a conversa, e não se perde.
    viewport.focus({ preventScroll: true });
    const id = first?.messages.at(-1) ?? point.id;
    scrollToMessage(viewport, id, (row) => (first ? endRect(row) : point.part > 0 ? lineRect(row) : undefined));
    onReading(id);
  }, [dismiss, viewport, first, point, onSubtask, onReading]);
  if (!side || side === "here") return null;

  const replies = newReplies(messages, point);
  const label = first ? t(first.asking ? "conversationNav.asking" : "conversationNav.newFailed")
    : replies > 0 ? t("conversationNav.newReplies", { count: replies })
      : t(point.grown ? "conversationNav.newContinued" : "conversationNav.new");
  const Icon = first?.task ? (first.asking ? CircleHelpIcon : XCircleIcon) : side === "above" ? ArrowUpIcon : ArrowDownIcon;
  return (
    // Com a novidade abaixo, este botão ocupa o lugar do "Ir para o fim da conversa" (`ConversationScroll`).
    <Button data-news={side} onClick={open}
      className={cx(
        "bg-bg pointer-events-auto absolute bottom-4 h-8 px-3 text-xs shadow-lg",
        side === "below" ? "end-6" : "end-18",
        first ? (first.asking ? "text-waiting" : "text-failed") : "text-primary",
      )}>
      <Icon aria-hidden className="size-3.5" /> {label}
    </Button>
  );
}
