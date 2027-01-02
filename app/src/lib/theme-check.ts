// O contraste de um tema, pelas contas da loja (`scripts/theme.py`, no agent-vision-store), e o que o editor faz com ele: apontar o que
// está difícil de ler, arrumar sozinho e tirar um tema inteiro de duas cores. Lá a conferência olha também as cores de estado do app e os
// fundos tingidos com o destaque.
import { contrast, formatOklch, parseOklch } from "@/lib/oklch";
import { CODE_COLORS, TERMINAL_COLORS, type ThemeColors, type ThemeParts } from "@/lib/package-themes";

export type ThemePart = "colors" | "code" | "terminal";
/** 0: claro, 1: escuro. */
export type ThemeMode = 0 | 1;
interface Rule {
  part: ThemePart;
  name: string;
  /** O fundo, entre as cores do tema. */
  face: string;
  mode: ThemeMode;
  least: number;
}
export interface ThemeProblem extends Rule {
  ratio: number;
}

const FACES = ["background", "surface", "muted"];
/** Tons que os programas usam como fundo ou texto apagado: os brancos no claro e os pretos no escuro. */
const FAINT: readonly (readonly string[])[] = [["white", "bright-white"], ["black", "bright-black"]];

/** O texto do botão vem por último: ele depende da cor do botão, que outra regra pode mudar. */
const RULES: readonly Rule[] = ([0, 1] as const).flatMap((mode): Rule[] => [
  ...FACES.flatMap((face): Rule[] => [
    ...["foreground", "muted-foreground", "primary"].map((name) => ({ part: "colors" as const, name, face, mode, least: 4.5 })),
    ...["input", "ring"].map((name) => ({ part: "colors" as const, name, face, mode, least: 3 })),
    ...CODE_COLORS.map((name) => ({ part: "code" as const, name, face, mode, least: name === "comment" ? 3 : 4.5 })),
  ]),
  ...TERMINAL_COLORS.filter((name) => !FAINT[mode]!.includes(name)).map((name) => ({ part: "terminal" as const, name, face: "background", mode, least: 3 })),
  { part: "colors", name: "primary-foreground", face: "primary", mode, least: 4.5 },
]);

const ratioOf = (theme: ThemeParts, { part, name, face, mode }: Rule, color = theme[part]![name]![mode]) => contrast(color, theme.colors[face]![mode]);

export const themeProblems = (theme: ThemeParts): ThemeProblem[] =>
  RULES.flatMap((rule) => {
    const ratio = theme[rule.part] ? ratioOf(theme, rule) : Infinity;
    return ratio < rule.least ? [{ ...rule, ratio }] : [];
  });

export const withColor = <T extends ThemeParts>(theme: T, part: ThemePart, name: string, mode: ThemeMode, color: string): T => {
  const colors = theme[part]!;
  const pair = colors[name]!;
  return { ...theme, [part]: { ...colors, [name]: mode === 0 ? [color, pair[1]] : [pair[0], color] } satisfies ThemeColors };
};

/** Clareia ou escurece, o mínimo, cada cor difícil de ler. Os fundos ficam: se um deles é de meio-tom, pode sobrar o que nenhum texto resolve. */
export function fixContrast<T extends ThemeParts>(theme: T): T {
  let next = theme;
  const seen = new Set<string>();
  for (const { part, name, mode } of RULES) {
    const key = `${part}.${name}.${mode}`;
    if (!next[part] || seen.has(key)) continue;
    seen.add(key);
    const rules = RULES.filter((rule) => rule.part === part && rule.name === name && rule.mode === mode);
    // A cor é escrita com três casas: uma folga pequena evita que o arredondamento a devolva para baixo do mínimo.
    const good = (color: string) => rules.every((rule) => ratioOf(next, rule, color) >= rule.least + 0.02);
    const now = next[part]![name]![mode];
    if (rules.every((rule) => ratioOf(next, rule) >= rule.least)) continue;
    const [l, c, h] = parseOklch(now)!;
    for (let step = 0.005; step <= 1; step += 0.005) {
      const color = [l + step, l - step].filter((value) => value >= 0 && value <= 1).map((value) => formatOklch([value, c, h])).find(good);
      if (!color) continue;
      next = withColor(next, part, name, mode, color);
      break;
    }
  }
  return next;
}

const between = (value: number) => Math.min(1, Math.max(0, value));

/** As outras oito cores de um modo, tiradas do fundo da página e do botão principal. */
export function deriveColors<T extends ThemeParts>(theme: T, mode: ThemeMode): T {
  const [l, c, h] = parseOklch(theme.colors.background![mode])!;
  const primary = theme.colors.primary![mode];
  const dark = l < 0.5;
  // Um fundo colorido tinge o resto, sem virar cor de texto.
  const tone = (light: number, chroma: number) => formatOklch([between(light), Math.min(c * chroma, 0.05), h]);
  const shift = (step: number) => l + (dark ? step : -step);
  const white = formatOklch([0.99, 0, 0]);
  const black = formatOklch([0.2, 0, 0]);
  const made: Record<string, string> = {
    surface: tone(l + (dark ? 0.03 : Math.min(0.02, 1 - l)), 1),
    muted: tone(shift(0.07), 1.1),
    border: tone(shift(0.12), 1.3),
    input: tone(0.6, 1.6),
    foreground: tone(dark ? 0.94 : 0.25, 0.8),
    "muted-foreground": tone(dark ? 0.78 : 0.47, 1.4),
    "primary-foreground": contrast(white, primary) >= contrast(black, primary) ? white : black,
    ring: primary,
  };
  const next = Object.entries(made).reduce((theme, [name, color]) => withColor(theme, "colors", name, mode, color), theme);
  // Só as cores do app deste modo: o outro e o código ficam como estão.
  const fixed = fixContrast({ colors: next.colors });
  return Object.keys(made).reduce((theme, name) => withColor(theme, "colors", name, mode, fixed.colors[name]![mode]), next);
}
