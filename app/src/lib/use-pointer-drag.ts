import { useEffect, useRef, type KeyboardEvent, type MouseEvent, type PointerEvent } from "react";

/**
 * Arraste pelo ponteiro, e não pelo arraste nativo do HTML: a janela do desktop pode interceptar o nativo. O ponteiro
 * fica preso no item pego, então soltar fora do contêiner (ou da janela) também chega aqui.
 *
 * - Só vira arraste depois de alguns px (`threshold`); antes disso é um clique comum.
 * - `Esc` desiste. O clique que o navegador manda ao soltar não chega ao item.
 * - O toque fica de fora: nele o gesto é rolar, e o menu do item faz o mesmo que arrastar.
 */
const THRESHOLD = 5;

export interface PointerDragOptions<T> {
  /** O que foi pego, ou `null` se ali não se arrasta. `handle` recebe o ponteiro e o teclado. */
  grab: (event: PointerEvent<HTMLElement>) => { handle: HTMLElement; item: T } | null;
  /** Quanto andar em cada eixo para começar (padrão: `THRESHOLD` nos dois). */
  threshold?: { x: number; y: number };
  start: (item: T, point: DragPoint) => void;
  move: (item: T, point: DragPoint) => void;
  drop: (item: T, point: DragPoint) => void;
  cancel: (item: T) => void;
}

export interface DragPoint {
  x: number;
  y: number;
  /** Onde o item foi pego. */
  fromX: number;
  fromY: number;
}

export function usePointerDrag<T>(options: PointerDragOptions<T>) {
  const active = useRef<{ id: number; handle: HTMLElement; item: T; x: number; y: number; moved: boolean } | null>(null);
  const suppressClick = useRef(false);
  const latest = useRef(options);
  latest.current = options;

  const cancel = () => {
    const drag = active.current;
    active.current = null;
    if (drag?.moved) latest.current.cancel(drag.item);
  };
  // O contêiner saiu da tela no meio do arraste.
  useEffect(() => cancel, []); // eslint-disable-line react-hooks/exhaustive-deps

  return {
    cancel,
    props: {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        suppressClick.current = false;
        if (event.button !== 0 || event.pointerType === "touch") return;
        const grabbed = options.grab(event);
        if (!grabbed) return;
        grabbed.handle.setPointerCapture(event.pointerId);
        active.current = { id: event.pointerId, ...grabbed, x: event.clientX, y: event.clientY, moved: false };
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        const drag = active.current;
        if (!drag || drag.id !== event.pointerId) return;
        const point = { x: event.clientX, y: event.clientY, fromX: drag.x, fromY: drag.y };
        if (!drag.moved) {
          const { x, y } = options.threshold ?? { x: THRESHOLD, y: THRESHOLD };
          if (Math.abs(point.x - drag.x) < x && Math.abs(point.y - drag.y) < y) return;
          drag.moved = true;
          options.start(drag.item, point);
        }
        options.move(drag.item, point);
      },
      onPointerUp: (event: PointerEvent<HTMLElement>) => {
        const drag = active.current;
        if (!drag || drag.id !== event.pointerId) return;
        active.current = null;
        if (!drag.moved) return;
        suppressClick.current = true;
        options.drop(drag.item, { x: event.clientX, y: event.clientY, fromX: drag.x, fromY: drag.y });
      },
      onPointerCancel: cancel,
      onLostPointerCapture: cancel,
      // O item pego tem o foco: não é preciso escutar o teclado da janela inteira.
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        if (event.key !== "Escape" || !active.current?.moved) return;
        event.preventDefault();
        event.stopPropagation();
        suppressClick.current = true;
        cancel();
      },
      onClickCapture: (event: MouseEvent<HTMLElement>) => {
        // `detail` 0 é o clique do teclado, que nunca vem de um arraste.
        if (suppressClick.current && event.detail > 0) {
          event.stopPropagation();
          // Num link, sem isto o navegador seguiria o endereço.
          event.preventDefault();
        }
        suppressClick.current = false;
      },
    },
  };
}
