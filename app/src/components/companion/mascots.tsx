// O corpo do mascote que vem com o app. Os outros são da loja, que os desenha com este mesmo formato (`fontes/mascote.mjs`, no
// agent-vision-store) e os gestos de `poses.tsx`. A cor da CLI (`--brand`) entra num detalhe.
import type { ReactNode } from "react";
import type { Mascot } from "@/lib/user-settings";
import type { Point } from "./poses";

export interface Body {
  /** O que fica atrás dos braços: rabo e pernas. */
  back: ReactNode;
  /** Tronco e cabeça, sem olhos nem boca. */
  front: ReactNode;
  /** O centro do olho esquerdo e do direito. */
  eyes: readonly [Point, Point];
  /** O centro da boca, ou `null` se o desenho já tem uma (o bico da coruja). */
  mouth: Point | null;
  /** De onde saem os braços. */
  shoulders: readonly [Point, Point];
  /** O traço do braço; sem `hand`, ele acaba na própria ponta (asa, tentáculo). */
  limb: { color: string; width: number; hand?: string };
}

export const BODIES: Record<Mascot, Body> = {
  owl: {
    back: <path d="M22 82Q26 76 30 82ZM34 82Q38 76 42 82Z" fill="#FF9F45" stroke="#FF9F45" strokeWidth="2.5" strokeLinejoin="round" />,
    front: (
      <>
        <path d="M17 48H47C50 62 46 79 32 79C18 79 14 62 17 48Z" fill="#46526F" />
        <path d="M23 58H41C42 68 39 75 32 75C25 75 22 68 23 58Z" fill="#F6ECD6" />
        <path d="M27 65l2.5 2.5 2.5-2.5 2.5 2.5 2.5-2.5" fill="none" stroke="#C9B48A" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        <path d="M7 11C13 13 18 13 23 11.5C29 10 35 10 41 11.5C46 13 51 13 57 11C59 17 58 21 55 24C57 41 48 54 32 54C16 54 7 41 9 24C6 21 5 17 7 11Z" fill="#53607F" />
        <circle cx="21.5" cy="31" r="11.5" fill="#F6ECD6" /><circle cx="42.5" cy="31" r="11.5" fill="#F6ECD6" />
        <path d="M32 36L35.5 40L32 46L28.5 40Z" fill="#FF9F45" stroke="#FF9F45" strokeWidth="1.6" strokeLinejoin="round" />
        <path d="M19 53.5Q32 59.5 45 53.5" fill="none" stroke="var(--brand)" strokeWidth="5" strokeLinecap="round" />
        <path d="M24 56L22 65" stroke="var(--brand)" strokeWidth="5" strokeLinecap="round" />
      </>
    ),
    eyes: [[22, 31], [42, 31]], mouth: null, shoulders: [[18, 59], [46, 59]],
    limb: { color: "#64739A", width: 9 },
  },
};
