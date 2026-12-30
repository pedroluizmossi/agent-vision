// Os gestos do companheiro, iguais para todo mascote: o rosto, onde vão as mãos e o que ele segura. As coordenadas são as do
// desenho de 64 de largura com os pés em y = 84; o corpo de cada mascote (`mascots.tsx`) encaixa nelas.
import type { ReactNode } from "react";
import type { CompanionMood } from "@/lib/companion";

export type Point = readonly [number, number];
export type Eyes = "open" | "up" | "down" | "big" | "happy" | "dizzy" | "calm" | "sad";
export type Mouth = "smile" | "flat" | "o" | "grin" | "wave" | "sad";

export interface Pose {
  eyes: Eyes;
  mouth: Mouth;
  left?: Point;
  right?: Point;
  /** O movimento do braço direito, com o que ele segura. */
  motion?: "hit" | "wave" | "look";
  /** O que a mão direita segura. */
  held?: (hand: Point) => ReactNode;
  /** O que fica no cenário, fora do balanço do corpo. */
  scene?: ReactNode;
}

/** Cada olho é desenhado em volta de (0, 0), e a boca também; quem põe no lugar é o mascote. */
export const EYE: Record<Eyes, (side: -1 | 1) => ReactNode> = {
  open: () => <><circle r="4.3" fill="currentColor" /><circle cx="1.5" cy="-1.5" r="1.4" fill="#fff" /></>,
  up: () => <><circle cx="1.5" cy="-2.5" r="4.3" fill="currentColor" /><circle cx="3" cy="-4" r="1.4" fill="#fff" /></>,
  down: () => <path d="M-4.3 0a4.3 4.3 0 0 0 8.6 0Z" fill="currentColor" />,
  big: () => <><circle r="5.6" fill="currentColor" /><circle cx="2" cy="-2" r="2" fill="#fff" /><circle cx="-2" cy="2.2" r="1" fill="#fff" /></>,
  happy: () => <path d="M-4.5 1.5Q0-6 4.5 1.5" strokeWidth="2.8" />,
  dizzy: () => <path d="M-3.4-3.4l6.8 6.8M3.4-3.4l-6.8 6.8" strokeWidth="2.6" />,
  calm: () => <path d="M-4.5-1Q0 4 4.5-1" strokeWidth="2.6" />,
  sad: (side) => <><circle cy="1" r="3.6" fill="currentColor" /><circle cx="1.2" cy="-.2" r="1.2" fill="#fff" /><path d={`M${-4 * side}-6.5L${4 * side}-4`} strokeWidth="2.2" /></>,
};

export const MOUTH: Record<Mouth, ReactNode> = {
  smile: <path d="M-4-1Q0 2.4 4-1" strokeWidth="2.2" />,
  flat: <path d="M-3 0H3" strokeWidth="2.2" />,
  o: <circle r="2.3" fill="currentColor" />,
  grin: <path d="M-4.5-2H4.5Q3.5 3.6 0 3.6Q-3.5 3.6-4.5-2Z" fill="currentColor" />,
  wave: <path d="M-4.5.5q2.2-2.6 4.5 0t4.5 0" strokeWidth="2" />,
  sad: <path d="M-4 1.5Q0-2 4 1.5" strokeWidth="2.2" />,
};

const WOOD = "#A9793F";
const SPARK = "var(--av-companion-spark)";
const SOFT = "var(--ui-muted-foreground)";

const Stars = ({ at }: { at: Point[] }) => at.map(([x, y]) => (
  <path key={`${x}-${y}`} d={`M${x} ${y - 5}l1.5 3.5 3.5 1.5-3.5 1.5-1.5 3.5-1.5-3.5-3.5-1.5 3.5-1.5Z`} fill={SPARK} className="av-companion-blink" />
));

/** A ponta da vara de pesca, de onde a linha desce. */
const ROD: Point = [84, 34];

export const POSES: Record<CompanionMood, Pose> = {
  thinking: {
    eyes: "up", mouth: "flat", right: [42, 54],
    scene: (
      <>
        <circle cx="61" cy="15" r="2" fill={SOFT} />
        <rect x="65" y="-2" width="31" height="15" rx="7.5" fill={SOFT} />
        {[73, 80.5, 88].map((x) => <circle key={x} cx={x} cy="5.5" r="2.2" fill="var(--ui-background)" className="av-companion-blink" />)}
      </>
    ),
  },
  writing: {
    eyes: "down", mouth: "smile", left: [18, 69], right: [46, 69],
    held: () => <><path d="M15 71L18 57H46L49 71Z" fill="#3B465C" /><rect x="10" y="70" width="44" height="4" rx="2" fill="#5F6A83" /><circle cx="32" cy="64" r="2.4" fill="var(--brand)" /></>,
    scene: <g stroke={SOFT} strokeWidth="3" strokeLinecap="round" className="av-companion-rise"><path d="M66 52H84" /><path d="M66 43H78" /><path d="M66 34H88" /></g>,
  },
  reading: {
    eyes: "open", mouth: "o", right: [54, 66], motion: "look",
    held: ([x, y]) => <><path d={`M${x} ${y}L${x + 3} ${y - 11}`} stroke={SPARK} strokeWidth="4.4" strokeLinecap="round" /><circle cx={x + 6} cy={y - 20} r="9.5" fill="#BFE6FF" fillOpacity=".4" stroke={SPARK} strokeWidth="3.4" /></>,
    scene: <><rect x="76" y="54" width="21" height="29" rx="3" fill="#F7F4EF" stroke="#7E8AA3" /><path d="M81 62H92M81 68H92M81 74H88" stroke="#7E8AA3" strokeWidth="2" /></>,
  },
  command: {
    eyes: "down", mouth: "grin", right: [54, 58], motion: "hit",
    held: ([x, y]) => <><path d={`M${x} ${y}L${x + 8} ${y - 20}`} stroke={WOOD} strokeWidth="4" strokeLinecap="round" /><rect x={x - 2} y={y - 29} width="21" height="11" rx="3" fill="#66728F" transform={`rotate(22 ${x + 8} ${y - 23})`} /></>,
    scene: <><rect x="72" y="61" width="22" height="22" rx="4" fill="var(--ui-muted)" stroke={SOFT} strokeWidth="2" /><path d="M78 68l4 4-4 4M85 76h4" fill="none" stroke="var(--ui-foreground)" strokeWidth="2" strokeLinecap="round" /></>,
  },
  working: { eyes: "open", mouth: "smile" },
  asking: {
    eyes: "big", mouth: "grin", right: [67, 44], motion: "wave",
    scene: <><path d="M75 28L70 37L83 28Z" fill="var(--color-waiting)" /><rect x="70" y="2" width="26" height="27" rx="9" fill="var(--color-waiting)" /><path d="M79 12.5a4.2 4.2 0 1 1 5.6 4c-1.2.5-1.6 1.2-1.6 2.4M83 23.6v.2" fill="none" stroke="var(--ui-background)" strokeWidth="3" strokeLinecap="round" /></>,
  },
  background: {
    eyes: "calm", mouth: "smile", right: [52, 66],
    held: ([x, y]) => <path d={`M${x} ${y}L${ROD[0]} ${ROD[1]}`} stroke={WOOD} strokeWidth="3" strokeLinecap="round" />,
    scene: <><path d={`M${ROD[0]} ${ROD[1]}V80`} stroke={SOFT} /><ellipse cx={ROD[0]} cy="82" rx="13" ry="3.4" fill="var(--color-running)" className="av-companion-blink" /></>,
  },
  retry: { eyes: "dizzy", mouth: "wave", scene: <Stars at={[[-3, 8], [66, 8], [74, 20]]} /> },
  done: { eyes: "happy", mouth: "grin", left: [-3, 44], right: [67, 44], scene: <Stars at={[[-6, 20], [80, 14], [88, 44], [76, 66]]} /> },
  failed: { eyes: "sad", mouth: "sad" },
  resting: { eyes: "calm", mouth: "smile" },
  stalled: {
    eyes: "calm", mouth: "o",
    scene: <g fill="none" stroke={SOFT} strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" className="av-companion-rise"><path d="M60 22h7l-7 8h7" /><path d="M71 9h9l-9 10h9" /></g>,
  },
};
