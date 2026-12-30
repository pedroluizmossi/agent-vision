// O companheiro: o corpo de um mascote na pose do momento. Só desenho: quem fala com o leitor de tela é a linha de estado. As
// animações ficam em `styles/companion.css`.
import type { CSSProperties } from "react";
import type { CompanionMood } from "@/lib/companion";
import type { BuiltinMascot } from "@/lib/user-settings";
import { BODIES, type Body } from "./mascots";
import { EYE, MOUTH, POSES, type Point } from "./poses";

const REST: readonly [Point, Point] = [[12, 72], [52, 72]];

/** O traço tem sempre os mesmos comandos: é o que deixa o CSS levar o braço de uma pose à outra. */
function Limb({ from: [fx, fy], to: [x, y], limb }: { from: Point; to: Point; limb: Body["limb"] }) {
  const bend = x > fx ? 2 : -2;
  return (
    <g className="av-companion-limb">
      <path d={`M${fx} ${fy}Q${(fx + x) / 2 + bend} ${(fy + y) / 2 + 3} ${x} ${y}`} fill="none" stroke={limb.color} strokeWidth={limb.width} strokeLinecap="round" />
      {limb.hand && <circle cx={x} cy={y} r="3.9" fill={limb.hand} />}
    </g>
  );
}

export function Companion({ mascot, mood, small = false }: { mascot: BuiltinMascot; mood: CompanionMood; small?: boolean }) {
  const { eyes, mouth, left = REST[0], right = REST[1], motion, held, scene } = POSES[mood];
  const body = BODIES[mascot];
  const [leftShoulder, rightShoulder] = body.shoulders;
  return (
    <svg
      aria-hidden
      viewBox={small ? "0 0 64 86" : "-12 -4 110 90"}
      data-mascot={mascot}
      data-mood={mood}
      className={small ? "av-companion h-7 shrink-0" : "av-companion h-13 shrink-0"}
    >
      <ellipse cx="32" cy="84" rx="19" ry="2" fill="#000" opacity=".2" />
      {!small && scene}
      <g className="av-companion-body">
        {body.back}
        <Limb from={leftShoulder} to={left} limb={body.limb} />
        {body.front}
        <g className="av-companion-face" fill="none" stroke="currentColor" strokeWidth="0" strokeLinecap="round">
          <g transform={`translate(${body.eyes[0].join(" ")})`}>{EYE[eyes](-1)}</g>
          <g transform={`translate(${body.eyes[1].join(" ")})`}>{EYE[eyes](1)}</g>
          {body.mouth && <g transform={`translate(${body.mouth.join(" ")})`}>{MOUTH[mouth]}</g>}
        </g>
        <g data-motion={motion} className="av-companion-arm" style={{ transformOrigin: `${rightShoulder[0]}px ${rightShoulder[1]}px` } satisfies CSSProperties}>
          <Limb from={rightShoulder} to={right} limb={body.limb} />
          {!small && held?.(right)}
        </g>
      </g>
    </svg>
  );
}
