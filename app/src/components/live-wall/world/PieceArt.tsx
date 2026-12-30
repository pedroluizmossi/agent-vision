import type { CSSProperties } from "react";
import { cx } from "@/lib/cx";
import type { Art, Spot } from "@/lib/skins";

const url = (value: string) => `url("${value}")`;

/** Uma arte do pacote. Os quadros andam pelo CSS (`styles/skins.css`): SVG e PNG tocam do mesmo jeito, e Reduzir animações para os dois. */
export function PieceArt({ art, className, style }: { art: Art; className?: string; style?: CSSProperties }) {
  return (
    <span
      aria-hidden
      data-pixelated={art.pixelated || undefined}
      data-dense={art.dense || undefined}
      data-animated={art.frames > 1 || undefined}
      className={cx("av-piece", className)}
      style={{
        width: art.width, height: art.height, "--art": url(art.url), "--art-night": url(art.nightUrl ?? art.url), "--art-filter": art.nightFilter ?? "none",
        "--frames": art.frames, "--seconds": `${art.seconds}s`, ...style,
      } as CSSProperties}
    />
  );
}

/** Uma arte com o pé num ponto do chão. */
export const PieceAt = ({ art, at: [x, y] }: { art: Art; at: Spot }) => (
  <PieceArt art={art} className="absolute" style={{ left: x - art.foot[0], top: y - art.foot[1] }} />
);
