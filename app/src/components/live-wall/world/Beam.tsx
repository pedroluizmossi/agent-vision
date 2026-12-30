import { useId } from "react";
import { beamPath } from "@/lib/live-world";
import type { Terrain } from "@/lib/skins";

/** Meia largura da poça de luz: cobre um mascote com folga. */
const LIGHT = 92;

/** A luz do farol sobre quem espera o usuário. Passa por cima de tudo, como luz, e não recebe clique. */
export function Beam({ id, lamp, terrain, asking, at }: {
  id: string;
  lamp: { x: number; y: number };
  terrain: Terrain;
  /** O lugar de quem espera. */
  asking: number;
  at: { x: number; y: number };
}) {
  const name = useId();
  const spot = terrain.spots[asking] ?? terrain.spots[0]!;
  const pool = { x: at.x - terrain.width / 2 + spot[0], y: at.y + spot[1] - 14, rx: LIGHT, ry: LIGHT * 0.5 };
  const path = beamPath(lamp, pool);
  return (
    <svg aria-hidden data-beam={id} className="av-world-beam" width="1" height="1">
      <defs>
        <linearGradient id={`${name}-ray`} gradientUnits="userSpaceOnUse" x1={lamp.x} y1={lamp.y} x2={pool.x} y2={pool.y}>
          <stop offset="0" stopColor="#ffe9a3" stopOpacity=".85" /><stop offset=".25" stopColor="#ffe9a3" stopOpacity=".4" /><stop offset="1" stopColor="#ffe9a3" stopOpacity="0" />
        </linearGradient>
        <radialGradient id={`${name}-pool`}>
          <stop offset="0" stopColor="#ffe9a3" stopOpacity=".55" /><stop offset=".6" stopColor="#ffe9a3" stopOpacity=".3" /><stop offset="1" stopColor="#ffe9a3" stopOpacity="0" />
        </radialGradient>
        <radialGradient id={`${name}-lamp`}>
          <stop offset="0" stopColor="#fff6d0" stopOpacity=".95" /><stop offset="1" stopColor="#ffe9a3" stopOpacity="0" />
        </radialGradient>
      </defs>
      {path && <path d={path} fill={`url(#${name}-ray)`} />}
      <ellipse cx={pool.x} cy={pool.y} rx={pool.rx} ry={pool.ry} fill={`url(#${name}-pool)`} />
      <circle cx={lamp.x} cy={lamp.y} r="26" fill={`url(#${name}-lamp)`} />
    </svg>
  );
}
