// Peças comuns dos cartões do mural.

import { useEffect, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Maximize2Icon, Minimize2Icon } from "lucide-react";

export const CARD = "border-line flex min-w-0 flex-col rounded-lg border";

export const cardButton = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Altura do cartão: a tela toda no foco, mais alto com poucos cartões, compacto na grade cheia. */
export const cardSize = (focused: boolean, roomy: boolean, compact: boolean) =>
  focused ? "h-full min-h-0" : compact ? "w-full" : roomy ? "max-h-[max(22rem,60vh)] flex-[1_1_26rem]" : "max-h-96 flex-[1_1_24rem]";

export interface CardFrame {
  compact: boolean;
  pin?: ReactNode;
  projectName?: string;

  /** O cartão ocupa a tela inteira (modo foco). */
  focused: boolean;
  /** Poucos cartões na seção: mais altura para cada um. */
  roomy: boolean;
  onFocus: () => void;
}

/** O botão que põe o cartão na tela inteira, ou o devolve ao mural. */
export function FocusButton({ name, focused, onFocus }: { name: string; focused: boolean; onFocus: () => void }) {
  const { t } = useTranslation();
  const label = focused ? t("live.unfocus") : t("live.focus", { name });
  return (
    <Button autoFocus={focused} className={cardButton} aria-label={label} title={label} aria-pressed={focused} onClick={onFocus}>
      {focused ? <Minimize2Icon aria-hidden className="size-4" /> : <Maximize2Icon aria-hidden className="size-4" />}
    </Button>
  );
}

/**
 * Mantém a lista no fim enquanto o usuário não rola para cima para ler. Rola a própria lista (e não
 * `scrollIntoView`, que também move a página e, nos navegadores novos, devolve uma Promise: devolvida
 * por um efeito, ela quebra a tela ao desmontar).
 */
export function useStickToEnd<T extends HTMLElement>(dep: unknown) {
  const ref = useRef<T>(null);
  const stuck = useRef(true);
  useEffect(() => {
    const el = ref.current;
    if (el && stuck.current) el.scrollTop = el.scrollHeight;
  }, [dep]);
  const onScroll = () => {
    const el = ref.current;
    if (el) stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };
  return { ref, onScroll };
}

/** Selo que separa as tarefas e chats do av das sessões abertas direto na CLI. */
export function SourceBadge({ kind = "task" }: { kind?: "task" | "chat" | "session" }) {
  const { t } = useTranslation();
  const label = kind === "session" ? t("live.badgeSession") : kind === "chat" ? t("live.badgeChat") : t("live.badgeTask");
  return (
    <span className="border-line text-muted-fg rounded-pill border px-2 py-px text-xs whitespace-nowrap">
      {label}
    </span>
  );
}
