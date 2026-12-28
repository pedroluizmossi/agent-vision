import type { Anchor } from "./tool-windows";

/**
 * Onde cai uma janela de ferramentas arrastada pelo botão da faixa. A regra é pura, sobre as medidas tiradas no começo do
 * arraste. **Todo ponto de uma faixa vale**, também o vazio entre os grupos; e a janela pode ser solta perto de uma borda
 * da tela, que é um alvo bem maior.
 */
export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface DropGeometry {
  /** A área de trabalho inteira, com as faixas. */
  area: Box;
  /** A borda de dentro de cada faixa. */
  leftStripe: number;
  rightStripe: number;
  /** O meio de cada botão, sem o arrastado, por posição. */
  middles: Record<Anchor, readonly number[]>;
  /** A altura da faixa esquerda em que o grupo de cima dá lugar ao de baixo. */
  split: number;
}

export interface ToolWindowDrop {
  anchor: Anchor;
  /** A ordem na faixa; `null` quando a janela foi solta na tela, e não na faixa. */
  index: number | null;
}

/** Quanto além da faixa ainda conta como ela: ninguém precisa mirar em 40 px. */
const STRIPE_SLACK = 20;
/** Até que fração da tela, a partir da borda, a janela encaixa ali. O miolo não muda nada. */
const DOCK_REACH = 0.3;

export function dropAt(x: number, y: number, { area, leftStripe, rightStripe, middles, split }: DropGeometry): ToolWindowDrop | null {
  // Acima fica o cabeçalho; dos outros lados o ponteiro saiu da janela, e vale a borda mais próxima.
  if (y < area.top) return null;
  const at = (anchor: Anchor): ToolWindowDrop => {
    const index = middles[anchor].findIndex((middle) => y < middle);
    return { anchor, index: index === -1 ? middles[anchor].length : index };
  };
  if (x < leftStripe + STRIPE_SLACK) return at(y < split ? "left" : "bottom");
  if (x > rightStripe - STRIPE_SLACK) return at("right");
  const width = rightStripe - leftStripe;
  const height = area.bottom - area.top;
  const [distance, anchor] = ([
    [(x - leftStripe) / width, "left"],
    [(rightStripe - x) / width, "right"],
    [(area.bottom - y) / height, "bottom"],
  ] as [number, Anchor][]).reduce((best, next) => (next[0] < best[0] ? next : best));
  return distance <= DOCK_REACH ? { anchor, index: null } : null;
}
