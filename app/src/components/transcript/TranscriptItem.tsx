import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { cx } from "@/lib/cx";

/**
 * Uma mensagem da conversa. As antigas (`resting`) pulam layout e pintura fora da tela (`content-visibility: auto`).
 *
 * A que já estava à vista e vira antiga, porque outra chegou, é medida antes. Ao ganhar o `content-visibility`, o navegador a
 * trata como fora da tela até o quadro seguinte e usa a altura provisória: sem a medida, uma resposta de 3.000 px passa a ter 120
 * por um instante, a conversa encolhe, e a rolagem que estava no fim é jogada para cima.
 */
export function TranscriptItem({ id, resting, className, children }: { id: string; resting: boolean; className?: string; children: ReactNode }) {
  const ref = useRef<HTMLLIElement>(null);
  // Já nasceu antiga (a conversa abrindo, ou a leva de cima): não há altura para medir, e medir todas custaria o que se quer poupar.
  const [bornResting] = useState(resting);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || !resting || bornResting) return;
    el.style.containIntrinsicBlockSize = `auto ${el.offsetHeight}px`;
    el.dataset.resting = "";
    return () => {
      delete el.dataset.resting;
      el.style.containIntrinsicBlockSize = "";
    };
  }, [resting, bornResting]);
  return (
    <li ref={ref} data-message={id} className={cx(className, resting && bornResting && "av-transcript-item")}>
      {children}
    </li>
  );
}
