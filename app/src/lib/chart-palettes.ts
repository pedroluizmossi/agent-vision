// As cores dos gráficos e das barras: seis papéis (`--chart-1` a `--chart-6`, no `index.css`), que a preferência **Cores dos gráficos** troca.
// Cores vizinhas ficam longe uma da outra também para quem é daltônico, e todas têm 3:1 com o fundo nos dois modos, menos a Pastel no claro, com 2:1 (`chart-palettes.test.ts`).
import type { ThemeColors } from "@/lib/package-themes";
import { isPalette, isPaletteChoice, PALETTES, type PaletteChoice } from "@/lib/palettes";

type ThemeColor = ThemeColors[string];
type Chart = readonly [ThemeColor, ThemeColor, ThemeColor, ThemeColor, ThemeColor, ThemeColor];

/** Cada cor tem a do modo claro primeiro e a do escuro depois. `app` é a mesma lista do `index.css`. */
export const CHART_PALETTES = {
  app: [
    ["oklch(0.627 0.171 252)", "oklch(0.698 0.161 252.1)"],
    ["oklch(0.645 0.175 47.6)", "oklch(0.693 0.19 47.6)"],
    ["oklch(0.613 0.115 175)", "oklch(0.686 0.127 174.6)"],
    ["oklch(0.551 0.115 78.2)", "oklch(0.594 0.121 78.3)"],
    ["oklch(0.599 0.184 357.7)", "oklch(0.685 0.155 357.6)"],
    ["oklch(0.486 0.19 299.9)", "oklch(0.604 0.209 300)"],
  ],
  ocean: [
    ["oklch(0.6 0.207 261.4)", "oklch(0.569 0.208 261.3)"],
    ["oklch(0.571 0.119 165.2)", "oklch(0.696 0.146 165.3)"],
    ["oklch(0.539 0.197 296.7)", "oklch(0.589 0.156 296.9)"],
    ["oklch(0.643 0.108 211)", "oklch(0.639 0.108 210.9)"],
    ["oklch(0.631 0.202 143.2)", "oklch(0.559 0.173 143.2)"],
    ["oklch(0.471 0.107 275.7)", "oklch(0.699 0.111 275.6)"],
  ],
  sunset: [
    ["oklch(0.659 0.185 45.4)", "oklch(0.586 0.162 45.9)"],
    ["oklch(0.667 0.203 345.6)", "oklch(0.596 0.193 345.9)"],
    ["oklch(0.638 0.129 91.8)", "oklch(0.611 0.124 92.1)"],
    ["oklch(0.591 0.169 313.7)", "oklch(0.653 0.127 314)"],
    ["oklch(0.484 0.112 61)", "oklch(0.699 0.162 61.1)"],
    ["oklch(0.55 0.209 5.1)", "oklch(0.699 0.203 5.1)"],
  ],
  pastel: [
    ["oklch(0.639 0.103 244.9)", "oklch(0.868 0.065 244.4)"],
    ["oklch(0.655 0.115 59.2)", "oklch(0.815 0.093 59)"],
    ["oklch(0.662 0.08 176.1)", "oklch(0.899 0.115 175.4)"],
    ["oklch(0.755 0.112 85.2)", "oklch(0.71 0.065 85.3)"],
    ["oklch(0.64 0.114 1.7)", "oklch(0.892 0.058 2.3)"],
    ["oklch(0.765 0.115 304.4)", "oklch(0.711 0.106 303.9)"],
  ],
} as const satisfies Record<string, Chart>;

/** As escolhas que só os gráficos têm. `accent`: tons da cor de destaque. */
export const CHART_NAMES = ["accent", "ocean", "sunset", "pastel"] as const;
type ChartName = (typeof CHART_NAMES)[number];
/** `app`: a paleta do app nas barras, e no Uso a cor de cada marca e projeto. `theme`: as do terminal do tema em uso. */
export type ChartChoice = PaletteChoice | ChartName;
const isChartName = (value: unknown): value is ChartName => (CHART_NAMES as readonly unknown[]).includes(value);
export const isChartChoice = (value: unknown): value is ChartChoice => isChartName(value) || isPaletteChoice(value);

/** As cores de um tema nos gráficos saem do terminal dele, na ordem que mais separa as vizinhas. O vermelho fica por último: parece erro. */
const FROM_TERMINAL = ["blue", "green", "magenta", "yellow", "cyan", "red"] as const;
/** Quanto da cor de destaque entra em cada tom, alternando forte e fraco para as vizinhas se distinguirem. */
const ACCENT = [100, 45, 75, 30, 60, 88];

const css = ([light, dark]: ThemeColor) => `light-dark(${light}, ${dark})`;

interface Themed {
  id: string;
  terminal?: ThemeColors | undefined;
}

/** As seis cores em vigor, em CSS, ou `null` para as do app. `themes` são os da loja e os da pessoa. */
export function chartColors({ chartColors: choice, preset }: { chartColors: ChartChoice; preset: string }, themes: readonly Themed[]): string[] | null {
  if (choice === "accent") return ACCENT.map((part) => (part === 100 ? "var(--ui-primary)" : `color-mix(in oklab, var(--ui-primary) ${part}%, var(--ui-background))`));
  if (choice === "ocean" || choice === "sunset" || choice === "pastel") return CHART_PALETTES[choice].map(css);
  const from = choice === "theme" ? preset : choice;
  const terminal = isPalette(from) ? PALETTES[from].terminal : themes.find(({ id }) => id === from)?.terminal;
  return terminal ? FROM_TERMINAL.map((name) => css(terminal[name]!)) : null;
}

export const APP_CHART = CHART_PALETTES.app.map(css);

/** As variáveis que trocam as cores do `index.css`. */
export const chartVars = (colors: readonly string[]): Record<string, string> => Object.fromEntries(colors.map((color, i) => [`--av-chart-${i + 1}`, color]));
