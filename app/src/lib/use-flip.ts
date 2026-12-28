import { useCallback, useRef } from "react";

/**
 * Animação FLIP das listas que mudam sozinhas (o daemon reordena, move de coluna, tira e põe itens).
 *
 * O hook devolve um `ref` para o contêiner. Os itens se identificam por `data-flip-id` (a `key` do React
 * não chega ao DOM). A cada mudança no DOM do contêiner, quem mudou de lugar sai visualmente da posição
 * antiga e desliza até a nova, e quem entrou faz um fade. A ordem, as colunas e os dados continuam vindo do
 * cache do Query; aqui só se anima o que o React já desenhou.
 *
 * Regras:
 * - Item que pertence a outro contêiner com `useFlip` dentro deste (ajudantes dentro de um cartão) é desse
 *   outro: cada item é de um contêiner só, o mais próximo.
 * - A posição de um item é relativa ao item com `data-flip-id` que o contém, ou ao contêiner. Assim o filho
 *   não anima de novo quando o pai já se moveu.
 * - A animação usa `transform` (via Web Animations), não `translate`: o `translate` fica para o `av-enter`.
 *   Se chega outra mudança no meio, o item parte de onde está na tela.
 * - Rolagem e mudança de tamanho do contêiner só remedem, sem animar.
 * - "Reduzir animações" (`data-av-motion` na raiz, ou o sistema) desliga tudo.
 * - Item que está sendo arrastado ou é a prévia do arrasto fica de fora.
 */

const DURATION = 260;
const EASING = "cubic-bezier(0.22, 1, 0.36, 1)";
/** Acima disso, medir a cada mudança custa mais do que a animação vale: só remede. */
const MAX_ITEMS = 400;
const IGNORE = "[data-dragging], [data-drag-preview]";

/**
 * Evento que pede a medida na hora, com o que está na tela: quem move os itens por conta própria (o arraste das abas) o manda
 * no contêiner logo antes de gravar a ordem nova.
 */
export const FLIP_MEASURE = "av-flip-measure";

type Pos = { x: number; y: number };

export type FlipOptions = {
  /** Fade de quem entra (padrão: sim). Desligue onde o item já tem a própria entrada. */
  enter?: boolean;
};

export function reducedMotion(): boolean {
  const pref = document.documentElement.dataset.avMotion;
  if (pref === "always") return true;
  if (pref === "never") return false;
  return !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
}

/** O deslocamento que o `transform` aplica agora no elemento (a animação em curso, se houver). */
function currentOffset(el: HTMLElement): Pos {
  const value = getComputedStyle(el).transform;
  if (!value || value === "none") return { x: 0, y: 0 };
  const matrix = new DOMMatrixReadOnly(value);
  return { x: matrix.m41, y: matrix.m42 };
}

export function useFlip<T extends HTMLElement>({ enter = true }: FlipOptions = {}): (el: T | null) => void {
  const cleanup = useRef<(() => void) | null>(null);
  const enterRef = useRef(enter);
  enterRef.current = enter;

  return useCallback((root: T | null) => {
    cleanup.current?.();
    cleanup.current = null;
    if (!root || typeof MutationObserver === "undefined" || typeof root.animate !== "function") return;
    root.dataset.flipRoot = "";

    /** Posição de layout (sem a animação do FLIP) da última medida. */
    let known = new Map<string, Pos>();
    const running = new Map<string, Animation>();

    const items = (): HTMLElement[] => {
      const all = root.querySelectorAll<HTMLElement>("[data-flip-id]");
      const own: HTMLElement[] = [];
      for (const el of all) {
        // O contêiner mais próximo é o dono; o próprio item pode ser contêiner de outros (`data-flip-root`).
        if (el.parentElement?.closest("[data-flip-root]") === root && !el.closest(IGNORE)) own.push(el);
      }
      return own;
    };

    const origin = (el: HTMLElement): Element => {
      const parent = el.parentElement?.closest("[data-flip-id], [data-flip-root]");
      return parent && root.contains(parent) ? parent : root;
    };

    /** Posição na tela relativa à origem, descontando o deslocamento do FLIP em curso. */
    const measure = (el: HTMLElement): Pos => {
      const box = el.getBoundingClientRect();
      const base = origin(el).getBoundingClientRect();
      const offset = running.has(el.dataset.flipId!) ? currentOffset(el) : { x: 0, y: 0 };
      return { x: box.left - base.left - offset.x, y: box.top - base.top - offset.y };
    };

    const snapshot = () => {
      const list = items();
      const next = new Map<string, Pos>();
      if (list.length <= MAX_ITEMS) for (const el of list) next.set(el.dataset.flipId!, measure(el));
      known = next;
    };

    const play = () => {
      const list = items();
      if (dirty || list.length > MAX_ITEMS || reducedMotion()) {
        dirty = false;
        if (remeasureTimer) {
          clearTimeout(remeasureTimer);
          remeasureTimer = 0;
        }
        for (const animation of running.values()) animation.cancel();
        running.clear();
        snapshot();
        return;
      }
      const next = new Map<string, Pos>();
      for (const el of list) {
        const id = el.dataset.flipId!;
        // Onde o item aparece agora (com a animação antiga, se ainda roda) antes de cancelá-la.
        const visual = running.has(id) ? currentOffset(el) : { x: 0, y: 0 };
        running.get(id)?.cancel();
        running.delete(id);
        const now = measure(el);
        next.set(id, now);
        const before = known.get(id);
        if (!before) {
          if (enterRef.current && known.size > 0) {
            el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 180, easing: EASING });
          }
          continue;
        }
        const dx = before.x + visual.x - now.x;
        const dy = before.y + visual.y - now.y;
        if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) continue;
        const animation = el.animate(
          [{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }],
          { duration: DURATION, easing: EASING },
        );
        running.set(id, animation);
        animation.onfinish = animation.oncancel = () => {
          if (running.get(id) === animation) running.delete(id);
        };
      }
      known = next;
    };

    // As mudanças de um mesmo commit do React chegam juntas num callback só.
    const mutations = new MutationObserver(play);
    mutations.observe(root, { childList: true, subtree: true, characterData: true });

    // Rolagem e tamanho mudam a posição sem ser "mudança": evita medir todos os itens a cada quadro do arrasto
    // e só atualiza a referência depois que estabilizar. Se uma mutação chegar no meio, `dirty` evita animar.
    let dirty = false;
    let remeasureTimer = 0;
    const remeasure = () => {
      dirty = true;
      if (remeasureTimer) clearTimeout(remeasureTimer);
      remeasureTimer = window.setTimeout(() => {
        remeasureTimer = 0;
        dirty = false;
        snapshot();
      }, 120);
    };
    const measureNow = () => {
      clearTimeout(remeasureTimer);
      remeasureTimer = 0;
      dirty = false;
      snapshot();
    };
    root.addEventListener(FLIP_MEASURE, measureNow);
    const resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(remeasure);
    resize?.observe(root);
    root.addEventListener("scroll", remeasure, { capture: true, passive: true });
    root.addEventListener("transitionend", remeasure);
    window.addEventListener("resize", remeasure);

    snapshot();

    cleanup.current = () => {
      mutations.disconnect();
      resize?.disconnect();
      root.removeEventListener(FLIP_MEASURE, measureNow);
      root.removeEventListener("scroll", remeasure, { capture: true });
      root.removeEventListener("transitionend", remeasure);
      window.removeEventListener("resize", remeasure);
      if (remeasureTimer) clearTimeout(remeasureTimer);
      for (const animation of running.values()) animation.cancel();
      delete root.dataset.flipRoot;
    };
  }, []);
}
