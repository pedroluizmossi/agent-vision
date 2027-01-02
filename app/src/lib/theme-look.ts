// De onde saem as cores do código e do terminal: do tema em uso, do padrão do app, de uma paleta pronta ou de outro tema.
import { chartColors, chartVars } from "@/lib/chart-palettes";
import { saveBlob } from "@/lib/image-actions";
import { codeVars, currentColors, hexPairs, terminalVars, themeCss, themeFile, type PackageTheme, type ThemeColors, type ThemeParts } from "@/lib/package-themes";
import { PALETTES, isPalette } from "@/lib/palettes";
import { currentStyle } from "@/lib/theme-style";
import type { UserSettings } from "@/lib/user-settings";

export type PalettePart = "code" | "terminal";

/** As cores em vigor, ou `null` para as do app. `themes` são os da loja e os da pessoa. */
export function paletteOf(part: PalettePart, settings: UserSettings, themes: readonly PackageTheme[]): ThemeColors | null {
  const field = part === "code" ? settings.codeColors : settings.terminalColors;
  const from = field === "theme" ? settings.preset : field;
  return isPalette(from) ? PALETTES[from][part] : themes.find((theme) => theme.id === from)?.[part] ?? null;
}

/** O CSS dos temas da pessoa e das cores do código, do terminal e dos gráficos em uso. */
export function ownLookCss(settings: UserSettings, themes: readonly PackageTheme[]): string {
  const [code, terminal] = [paletteOf("code", settings, themes), paletteOf("terminal", settings, themes)];
  const charts = chartColors(settings, themes);
  const vars = { ...(code && codeVars(code)), ...(terminal && terminalVars(terminal)), ...(charts && chartVars(charts)) };
  const rules = Object.entries(vars).map(([name, value]) => `${name}:${value}`).join(";");
  return [themeCss(settings.myThemes), rules && `:root{${rules}}`].filter(Boolean).join("\n");
}

/** O que o app usa sem paleta: o GitHub no código, e as do terminal de sempre (`[claro, escuro]`). */
export const APP_PALETTE = {
  code: hexPairs({
    comment: ["#6a737d", "#6a737d"], keyword: ["#d73a49", "#f97583"], string: ["#032f62", "#9ecbff"], constant: ["#005cc5", "#79b8ff"],
    function: ["#6f42c1", "#b392f0"], variable: ["#e36209", "#ffab70"], tag: ["#22863a", "#85e89d"],
  }),
  terminal: hexPairs({
    black: ["#24292f", "#1d1f21"], red: ["#cf222e", "#cc6666"], green: ["#116329", "#b5bd68"], yellow: ["#4d2d00", "#f0c674"],
    blue: ["#0969da", "#81a2be"], magenta: ["#8250df", "#b294bb"], cyan: ["#1b7c83", "#8abeb7"], white: ["#6e7781", "#c5c8c6"],
    "bright-black": ["#57606a", "#666666"], "bright-red": ["#a40e26", "#d54e53"], "bright-green": ["#1a7f37", "#b9ca4a"], "bright-yellow": ["#633c01", "#e7c547"],
    "bright-blue": ["#218bff", "#7aa6da"], "bright-magenta": ["#a475f9", "#c397d8"], "bright-cyan": ["#3192aa", "#70c0b1"], "bright-white": ["#8c959f", "#eaeaea"],
  }),
} satisfies Record<PalettePart, ThemeColors>;

/** A aparência de agora como um tema, com a cor de destaque escolhida. O que é padrão do app fica de fora. */
export function currentTheme(settings: UserSettings, themes: readonly PackageTheme[]): ThemeParts {
  const [code, terminal, style] = [paletteOf("code", settings, themes), paletteOf("terminal", settings, themes), currentStyle(settings)];
  return { colors: currentColors(), ...(code && { code }), ...(terminal && { terminal }), ...(style && { style }) };
}

/** Baixa um tema: é o arquivo que um pacote da loja pede. */
export const exportTheme = (theme: ThemeParts) => saveBlob(new Blob([themeFile(theme)], { type: "application/json" }), "theme.json");
