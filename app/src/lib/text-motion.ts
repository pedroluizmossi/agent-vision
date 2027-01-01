import { createContext, useContext, useSyncExternalStore } from "react";
import type { AnimateOptions } from "streamdown";
import { useUserSettings } from "@/lib/settings-context";
import type { ReduceMotion, TextAnimation } from "@/lib/user-settings";

/**
 * Entrada do texto novo na tela.
 *
 * - **Conversa:** o Streamdown anima só as palavras que chegam (`animated` com `isAnimating`), uma depois da
 *   outra, mas nunca mais que `maxBacklogMs` atrás do texto recebido: um bloco grande entra num degradê
 *   rápido em vez de segurar a leitura. Só a resposta ao vivo e o que chega com a conversa aberta animam; o
 *   histórico aparece parado (`components/Transcript.tsx`).
 * - **Mural:** a classe `av-text-enter` (em `index.css`), que segue `data-av-text-motion` na raiz.
 * - **Reduzir animações** (ou o sistema pedindo menos movimento) desliga tudo, inclusive o cursor: o CSS
 *   global zera a duração, mas o atraso entre palavras deixaria texto invisível por um instante.
 */

const STREAMDOWN_ANIMATION: Record<Exclude<TextAnimation, "off">, NonNullable<AnimateOptions["animation"]>> = {
  fade: "fadeIn",
  blur: "blurIn",
  slide: "slideUp",
};

/** Teto do atraso da animação em relação ao texto que já chegou. */
const MAX_BACKLOG_MS = 320;
const WORD_DURATION_MS = 200;

/** Tempo máximo até a última palavra de uma parte já recebida terminar de aparecer. */
export const TEXT_ENTRY_MS = MAX_BACKLOG_MS + WORD_DURATION_MS;

export type TextMotion = {
  /** Opções do `animated` do Streamdown, ou `null` sem animação. */
  animate: AnimateOptions | null;
  caret: boolean;
};

export function textMotion(
  settings: { textAnimation: TextAnimation; textCaret: boolean; reduceMotion: ReduceMotion },
  systemReduced: boolean,
): TextMotion {
  if (motionReduced(settings.reduceMotion, systemReduced)) return { animate: null, caret: false };
  return {
    animate: settings.textAnimation === "off"
      ? null
      : { animation: STREAMDOWN_ANIMATION[settings.textAnimation], duration: WORD_DURATION_MS, stagger: 12, sep: "word", maxBacklogMs: MAX_BACKLOG_MS },
    caret: settings.textCaret,
  };
}

const QUERY = "(prefers-reduced-motion: reduce)";

function subscribe(onChange: () => void) {
  const media = window.matchMedia?.(QUERY);
  media?.addEventListener?.("change", onChange);
  return () => media?.removeEventListener?.("change", onChange);
}

const systemReduced = () => !!window.matchMedia?.(QUERY).matches;

/** Se o app deve evitar movimento: a preferência **Reduzir animações** e, em "Seguir sistema", o que ele pede. */
export function motionReduced(setting: ReduceMotion, system = systemReduced()): boolean {
  return setting === "always" || (setting === "system" && system);
}

/**
 * O texto novo entra sem animação aqui dentro. O efeito põe cada palavra num elemento, com uma animação própria: com vários chats
 * recebendo texto no Canvas do Ao vivo são centenas ao mesmo tempo, e o navegador passa o quadro todo recalculando estilo.
 */
export const StillText = createContext(false);

export function useTextMotion(): TextMotion {
  const still = useContext(StillText);
  const settings = useUserSettings();
  const reduced = useSyncExternalStore(subscribe, systemReduced, () => false);
  return textMotion(still ? { ...settings, textAnimation: "off" } : settings, reduced);
}
