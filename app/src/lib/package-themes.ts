// Os temas que vêm da loja: dez cores que viram as variáveis do tema, e nada mais. A cor é conferida de novo aqui, porque entra no CSS da
// página. `public/appearance.js` repete a conferência para o tema em uso entrar antes da primeira pintura.
import type { CSSProperties } from "react";

export type ThemeColors = Readonly<Record<string, readonly [light: string, dark: string]>>;

/** A variável de cada cor. `appearance-boot.test.ts` confere que o script de abertura tem a mesma lista. */
export const THEME_VARS = {
  background: "--ui-background",
  foreground: "--ui-foreground",
  muted: "--ui-muted",
  "muted-foreground": "--ui-muted-foreground",
  border: "--ui-border",
  input: "--ui-input",
  surface: "--av-surface",
  primary: "--av-preset-primary",
  "primary-foreground": "--av-preset-primary-foreground",
  ring: "--av-preset-ring",
} as const;

const COLOR = /^oklch\([\d.]{1,8} [\d.]{1,8} [\d.]{1,8}\)$/;

/** As variáveis do tema, ou `null` se falta uma cor ou alguma não está no formato. */
export function themeVars(colors: ThemeColors): Record<string, string> | null {
  const vars: Record<string, string> = {};
  for (const [name, variable] of Object.entries(THEME_VARS)) {
    const pair = colors[name];
    if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((color) => COLOR.test(color))) return null;
    vars[variable] = `light-dark(${pair[0]}, ${pair[1]})`;
  }
  return vars;
}

/** As cores direto num elemento, para a prévia de um tema que não está em uso. */
export const themeStyle = (colors: ThemeColors) => (themeVars(colors) ?? {}) as CSSProperties;

export interface PackageTheme {
  id: string;
  colors: ThemeColors;
}

/** Os mesmos seletores dos temas do app: a página inteira e a miniatura das Configurações. */
export function themeCss(themes: readonly PackageTheme[]): string {
  return themes.flatMap(({ id, colors }) => {
    const vars = themeVars(colors);
    return vars ? [`:root[data-av-preset="${id}"],[data-av-preview="${id}"]{${Object.entries(vars).map(([name, value]) => `${name}:${value}`).join(";")}}`] : [];
  }).join("\n");
}

const STYLE_ID = "av-package-themes";
/** O tema em uso, para o script de abertura. */
export const BOOT_THEME = "av.theme";

/** Põe os temas na página. O script de abertura cria o mesmo elemento, e aqui ele é reaproveitado. */
export function applyPackageThemes(css: string) {
  let style = document.getElementById(STYLE_ID);
  if (!css && !style) return;
  if (!style) {
    style = document.createElement("style");
    style.id = STYLE_ID;
    document.head.append(style);
  }
  if (style.textContent !== css) style.textContent = css;
}

export function saveBootTheme(theme: PackageTheme | null) {
  if (theme) localStorage.setItem(BOOT_THEME, JSON.stringify(theme));
  else localStorage.removeItem(BOOT_THEME);
}
