// O corpo de cada mascote. Mascote novo: um desenho aqui, com os encaixes dele, o id em `MASCOTS` (`lib/user-settings.ts`) e o
// nome nos dois idiomas; os gestos (`poses.tsx`) já valem. A cor da CLI (`--brand`) entra num detalhe.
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
  robot: {
    back: <><path d="M26 74V80M38 74V80" stroke="#7E8AA3" strokeWidth="5.5" strokeLinecap="round" /><path d="M22.5 82H28M36 82H41.5" stroke="#5F6A83" strokeWidth="4.6" strokeLinecap="round" /></>,
    front: (
      <>
        <rect x="18.5" y="55" width="27" height="21" rx="8" fill="#A3AEC4" />
        <circle cx="32" cy="66.5" r="4" fill="var(--brand)" />
        <path d="M32 15V9" stroke="#7E8AA3" strokeWidth="3.5" strokeLinecap="round" />
        <circle cx="32" cy="6" r="4.7" fill="var(--brand)" />
        <rect x="4" y="26" width="9" height="14" rx="4" fill="#7E8AA3" />
        <rect x="51" y="26" width="9" height="14" rx="4" fill="#7E8AA3" />
        <rect x="8.5" y="14" width="47" height="43" rx="14" fill="#C3CBDA" />
        <path d="M8.5 43C13 49 51 49 55.5 43C55.5 51 49.7 57 42 57H22C14.3 57 8.5 51 8.5 43Z" fill="#A3AEC4" />
        <rect x="14" y="21" width="36" height="26" rx="10" fill="#1D2130" />
      </>
    ),
    eyes: [[24, 32], [40, 32]], mouth: [32, 40], shoulders: [[20, 63], [44, 63]],
    limb: { color: "#7E8AA3", width: 5, hand: "#C3CBDA" },
  },
  cat: {
    back: (
      <>
        <path className="av-companion-tail" d="M22 77C8 80 0 72 5 62" fill="none" stroke="#7683A3" strokeWidth="6" strokeLinecap="round" />
        <path d="M26 74V80M38 74V80" stroke="#8F9BB8" strokeWidth="8" strokeLinecap="round" />
        <path d="M23 81.5H28M36 81.5H41" stroke="#F7F4EF" strokeWidth="5" strokeLinecap="round" />
      </>
    ),
    front: (
      <>
        <rect x="18" y="50" width="28" height="29" rx="11" fill="#8F9BB8" />
        <ellipse cx="32" cy="70" rx="8" ry="8" fill="#F7F4EF" />
        <path d="M10.5 34C8.5 24 9 12.5 11 7.5C11.7 5.8 13.5 5.6 14.9 6.7L30 18Z" fill="#8F9BB8" />
        <path d="M53.5 34C55.5 24 55 12.5 53 7.5C52.3 5.8 50.5 5.6 49.1 6.7L34 18Z" fill="#8F9BB8" />
        <path d="M13.8 22C13.3 17 13.5 13.5 14.2 11.3L22.5 17.5Z" fill="#F4A7B9" />
        <path d="M50.2 22C50.7 17 50.5 13.5 49.8 11.3L41.5 17.5Z" fill="#F4A7B9" />
        <ellipse cx="32" cy="36" rx="24" ry="20.5" fill="#8F9BB8" />
        <path d="M27 17.5V23M32 16.5V25M37 17.5V23" stroke="#66728F" strokeWidth="2.8" strokeLinecap="round" />
        <path d="M32 39C35.5 37 44 39.5 43.5 46C43 51.5 37.5 54 32 54C26.5 54 21 51.5 20.5 46C20 39.5 28.5 37 32 39Z" fill="#F7F4EF" />
        <path d="M15 43L4.5 40.5M15 47L5.5 49M49 43L59.5 40.5M49 47L58.5 49" stroke="#66728F" strokeWidth="1.6" strokeLinecap="round" />
        <circle cx="15.5" cy="40" r="2.5" fill="#F28CA5" opacity=".7" /><circle cx="48.5" cy="40" r="2.5" fill="#F28CA5" opacity=".7" />
        <path d="M29.5 40.5H34.5L32 43.8Z" fill="#E8708D" stroke="#E8708D" strokeLinejoin="round" />
        <path d="M21 56.5Q32 62 43 56.5" fill="none" stroke="var(--brand)" strokeWidth="4" strokeLinecap="round" />
        <circle cx="32" cy="62.5" r="3.4" fill="var(--brand)" stroke="#F7F4EF" />
      </>
    ),
    eyes: [[22, 33], [42, 33]], mouth: [32, 48.5], shoulders: [[21, 63], [43, 63]],
    limb: { color: "#7683A3", width: 6.5, hand: "#F7F4EF" },
  },
  octopus: {
    back: (
      <>
        <path d="M21 56C21 70 19 78 11 79M43 56C43 70 45 78 53 79" fill="none" stroke="#7453C0" strokeWidth="7.5" strokeLinecap="round" />
        <path d="M28 57C28 70 28 80 22 80.5M36 57C36 70 36 80 42 80.5" fill="none" stroke="#8E6BD8" strokeWidth="7.5" strokeLinecap="round" />
      </>
    ),
    front: (
      <>
        <path d="M10 33C10 20 19.5 10 32 10C44.5 10 54 20 54 33C54 40 51 44 49.5 48C48 54 41 58 32 58C23 58 16 54 14.5 48C13 44 10 40 10 33Z" fill="#8E6BD8" />
        <path d="M17 26C19 20 23 16.6 28 15.5" fill="none" stroke="#B9A2F2" strokeWidth="3" strokeLinecap="round" />
        <circle cx="42" cy="18.5" r="2.3" fill="#7453C0" /><circle cx="47" cy="24.5" r="1.6" fill="#7453C0" />
        <circle cx="23" cy="35" r="7" fill="#fff" /><circle cx="41" cy="35" r="7" fill="#fff" />
        <circle cx="16.5" cy="44" r="2.7" fill="#F28CA5" opacity=".8" /><circle cx="47.5" cy="44" r="2.7" fill="#F28CA5" opacity=".8" />
        <path d="M32 58L23 53.5V63.5ZM32 58L41 53.5V63.5Z" fill="var(--brand)" stroke="var(--brand)" strokeWidth="2" strokeLinejoin="round" />
        <circle cx="32" cy="58.5" r="2.6" fill="#fff" />
      </>
    ),
    eyes: [[23, 35], [41, 35]], mouth: [32, 46], shoulders: [[17, 55], [47, 55]],
    limb: { color: "#8E6BD8", width: 7.5 },
  },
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
  fox: {
    back: (
      <>
        <path className="av-companion-tail" d="M23 77C6 82-6 70 1 55C4 49 11 51 11 57C11 64 17 66 25 66Z" fill="#DD6B26" />
        <path className="av-companion-tail" d="M0 57C0 51 5 47 9 50C12 53 11 57 11 59C7 57 3 57 0 57Z" fill="#FFF4E6" />
        <path d="M26 74V80M38 74V80" stroke="#7A3614" strokeWidth="7.5" strokeLinecap="round" />
        <path d="M23 81.5H28M36 81.5H41" stroke="#7A3614" strokeWidth="5" strokeLinecap="round" />
      </>
    ),
    front: (
      <>
        <rect x="19" y="50" width="26" height="28" rx="11" fill="#DD6B26" />
        <ellipse cx="32" cy="68" rx="7.5" ry="9" fill="#FFF4E6" />
        <path d="M11.5 31C9.5 21 10 12 12.5 7.5C13.4 5.9 15.3 5.8 16.6 7C21 10.8 25 15 28 20Z" fill="#DD6B26" />
        <path d="M52.5 31C54.5 21 54 12 51.5 7.5C50.6 5.9 48.7 5.8 47.4 7C43 10.8 39 15 36 20Z" fill="#DD6B26" />
        <path d="M14.6 23C13.8 17.5 14 13.5 15 11.2C18.4 14 21 17 22.8 19.6ZM49.4 23C50.2 17.5 50 13.5 49 11.2C45.6 14 43 17 41.2 19.6Z" fill="#7A3614" />
        <path d="M32 16.5C43 16.5 51 22.5 53.5 31C54.5 34.5 57 37 59.5 38.5C56 46 45 55 32 55C19 55 8 46 4.5 38.5C7 37 9.5 34.5 10.5 31C13 22.5 21 16.5 32 16.5Z" fill="#DD6B26" />
        <path d="M4.5 38.5C13 39.5 17 35 22.5 35C27.5 35 30 38 32 41C34 38 36.5 35 41.5 35C47 35 51 39.5 59.5 38.5C56 46 45 55 32 55C19 55 8 46 4.5 38.5Z" fill="#FFF4E6" />
        <path d="M29 40.2C30.5 39.3 33.5 39.3 35 40.2C36 40.9 35.7 42 34.8 42.8L33 44.3C32.4 44.8 31.6 44.8 31 44.3L29.2 42.8C28.3 42 28 40.9 29 40.2Z" fill="#1D2130" />
        {/* A borda clara separa o cachecol do pelo quando a cor da CLI também é laranja. */}
        <path d="M20 56Q32 62 44 56M41 58L43 67" fill="none" stroke="#FFF4E6" strokeWidth="8" strokeLinecap="round" />
        <path d="M20 56Q32 62 44 56" fill="none" stroke="var(--brand)" strokeWidth="5" strokeLinecap="round" />
        <path d="M41 58L43 67" stroke="var(--brand)" strokeWidth="5" strokeLinecap="round" />
      </>
    ),
    eyes: [[22, 31], [42, 31]], mouth: [32, 49], shoulders: [[21, 63], [43, 63]],
    limb: { color: "#C95A1A", width: 6.5, hand: "#7A3614" },
  },
  turtle: {
    back: (
      <>
        <ellipse cx="32" cy="64" rx="24" ry="17" fill="#3F9A45" />
        <ellipse cx="32" cy="63" rx="20.5" ry="14" fill="#5DB65A" />
        <path d="M24 74V80M40 74V80" stroke="#A5D86E" strokeWidth="9" strokeLinecap="round" />
      </>
    ),
    front: (
      <>
        <rect x="19.5" y="50" width="25" height="27" rx="11" fill="#F0DDA6" />
        <path d="M20.5 62H43.5M22 69.5H42" stroke="#CDB478" strokeWidth="1.8" strokeLinecap="round" />
        <ellipse cx="32" cy="34.5" rx="23" ry="21" fill="#A5D86E" />
        <path d="M10.5 27C13 17.5 21.5 11.5 32 11.5S51 17.5 53.5 27C40 21.5 24 21.5 10.5 27Z" fill="#8DC85A" />
        <path d="M9.7 28.5C24 21.5 40 21.5 54.3 28.5L53.6 23.5C40 16.5 24 16.5 10.4 23.5Z" fill="var(--brand)" />
        <path d="M53 25L62.5 20.5L60 26L63 31Z" fill="var(--brand)" stroke="var(--brand)" strokeWidth="2" strokeLinejoin="round" />
        <circle cx="15.5" cy="43" r="2.7" fill="#F28B82" opacity=".7" /><circle cx="48.5" cy="43" r="2.7" fill="#F28B82" opacity=".7" />
      </>
    ),
    eyes: [[22.5, 36], [41.5, 36]], mouth: [32, 45], shoulders: [[19, 61], [45, 61]],
    limb: { color: "#8DC85A", width: 7, hand: "#A5D86E" },
  },
  bee: {
    back: (
      <>
        <ellipse cx="8" cy="54" rx="13" ry="9" transform="rotate(28 8 54)" fill="#F2F7FF" stroke="#A9B7CE" strokeWidth="1.8" />
        <ellipse cx="56" cy="54" rx="13" ry="9" transform="rotate(-28 56 54)" fill="#F2F7FF" stroke="#A9B7CE" strokeWidth="1.8" />
        <path d="M27 75V81M37 75V81" stroke="#3A3C4E" strokeWidth="5" strokeLinecap="round" />
      </>
    ),
    front: (
      <>
        <path d="M26 15C25.5 9.5 23 6 19 5M38 15C38.5 9.5 41 6 45 5" fill="none" stroke="#3A3C4E" strokeWidth="2.6" strokeLinecap="round" />
        <circle cx="18" cy="4.8" r="3" fill="#3A3C4E" /><circle cx="46" cy="4.8" r="3" fill="#3A3C4E" />
        <ellipse cx="32" cy="64" rx="15.5" ry="14.5" fill="#F5C043" />
        <path d="M17.3 62.5C25 65.5 39 65.5 46.7 62.5C47 64.5 46.9 66.5 46.4 68.3C38 71 26 71 17.6 68.3C17.1 66.5 17 64.5 17.3 62.5ZM20 72.3C27.5 74.3 36.5 74.3 44 72.3C42 75.3 39 77.3 36 78.2H28C25 77.3 22 75.3 20 72.3Z" fill="#3A3C4E" />
        <ellipse cx="32" cy="34" rx="22" ry="20.5" fill="#F5C043" />
        <path d="M15.5 25C17.5 20.5 20.5 18 24.5 16.5" fill="none" stroke="#FFF0B8" strokeWidth="3" strokeLinecap="round" />
        <circle cx="16.5" cy="41" r="2.7" fill="#E8833A" opacity=".6" /><circle cx="47.5" cy="41" r="2.7" fill="#E8833A" opacity=".6" />
        <path d="M32 56.5L24 52.5V60.5ZM32 56.5L40 52.5V60.5Z" fill="var(--brand)" stroke="var(--brand)" strokeWidth="2" strokeLinejoin="round" />
      </>
    ),
    eyes: [[23, 33.5], [41, 33.5]], mouth: [32, 43.5], shoulders: [[19, 62], [45, 62]],
    limb: { color: "#3A3C4E", width: 4.5, hand: "#3A3C4E" },
  },
};
