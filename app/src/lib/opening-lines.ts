import { useEffect } from "react";
import { tauri } from "@/lib/tauri";

// As linhas que se desenham enquanto o app abre (`public/boot.js`): o contorno do cabeçalho, das faixas e dos painéis, onde eles
// vão ficar. Em vez de refazer as contas do layout e do tema, o app mede o que está na tela e guarda só a geometria.

/** Um eixo: onde começa, o tamanho e onde termina, em px das bordas da janela. `null` é o que a janela decide ao mudar de tamanho. */
type Axis = readonly [start: number | null, size: number | null, end: number | null];

export interface OpeningLine {
  x: Axis;
  y: Axis;
  /** As bordas: cima, direita, baixo e esquerda. */
  border: readonly number[];
  radius: number;
}

export const OPENING_LINES = "av.opening";

/** Na ordem em que se desenham. As janelas flutuantes ficam de fora: são filhas diretas da área de trabalho. */
const AREAS = [
  ".app-header",
  ".av-workbench > [data-stripe]",
  '.av-workbench > [data-slot="resizable"] [data-tool-window]:not(.contents)',
  '.av-workbench > [data-slot="resizable"] > [data-slot="resizable-handle"]',
  '.av-workbench > [data-slot="resizable"] > [data-slot="resizable-panel"] > [data-slot="resizable"] > [data-slot="resizable-handle"]',
  "[data-workbench-main]",
];

const round = (value: number) => Math.round(value * 10) / 10;

/** O que passa da metade da janela estica com ela; o resto fica do mesmo tamanho, preso à borda mais próxima. */
export function axis(start: number, end: number, total: number): Axis {
  const size = end - start;
  const after = total - end;
  if (size > total / 2) return [round(start), null, round(after)];
  return start <= after ? [round(start), round(size), null] : [null, round(size), round(after)];
}

const clear = (color: string) => color === "transparent" || /[,/] ?0\)$/.test(color);

export function measureLines(): OpeningLine[] {
  const { innerWidth: width, innerHeight: height } = window;
  return AREAS.flatMap((area) => [...document.querySelectorAll<HTMLElement>(area)]).flatMap((element) => {
    const box = element.getBoundingClientRect();
    if (box.width < 1 || box.height < 1) return [];
    const style = getComputedStyle(element);
    const sides = ["Top", "Right", "Bottom", "Left"] as const;
    let border = sides.map((side) => (clear(style[`border${side}Color`]) ? 0 : Number.parseFloat(style[`border${side}Width`]) || 0));
    // O divisor entre dois painéis não tem borda: ele é a linha.
    if (Math.min(box.width, box.height) <= 2) {
      if (clear(style.backgroundColor)) return [];
      border = box.width > box.height ? [box.height, 0, 0, 0] : [0, 0, 0, box.width];
    }
    if (!border.some((side) => side > 0)) return [];
    return [{ x: axis(box.left, box.right, width), y: axis(box.top, box.bottom, height), border: border.map(round), radius: round(Number.parseFloat(style.borderTopLeftRadius) || 0) }];
  });
}

const SETTLE_MS = 1_000;

/** Guarda as linhas depois que o layout para de mudar. A tela do centro e o cabeçalho mudam de tamanho com qualquer painel. */
export function useOpeningLines() {
  useEffect(() => {
    if (!tauri() || typeof ResizeObserver === "undefined") return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const save = () => {
      const lines = measureLines();
      // Sem o cabeçalho a tela não é a do app (um erro, por exemplo).
      if (!lines.length) return;
      try {
        localStorage.setItem(OPENING_LINES, JSON.stringify(lines));
      } catch {
        // Sem espaço: a próxima abertura usa as anteriores.
      }
    };
    const observer = new ResizeObserver(() => {
      clearTimeout(timer);
      timer = setTimeout(save, SETTLE_MS);
    });
    for (const area of [".app-header", "[data-workbench-main]"]) {
      const element = document.querySelector(area);
      if (element) observer.observe(element);
    }
    return () => {
      clearTimeout(timer);
      observer.disconnect();
    };
  }, []);
}
