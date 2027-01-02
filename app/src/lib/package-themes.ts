// Os temas da loja e os da pessoa: dez cores que viram as variáveis do tema e, se houver, as do código e as do terminal. A cor é conferida
// de novo aqui, porque entra no CSS da página. `public/appearance.js` repete a conferência para o tema em uso entrar antes da primeira pintura.
import type { CSSProperties } from "react";
import { formatOklch, hexToOklch } from "@/lib/oklch";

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

/** As cores do código. O texto comum usa a do tema. */
export const CODE_COLORS = ["comment", "keyword", "string", "constant", "function", "variable", "tag"] as const;
const HUES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;
/** As 16 cores do terminal. O fundo, o texto e o cursor são os do tema. */
export const TERMINAL_COLORS = [...HUES, ...HUES.map((hue) => `bright-${hue}` as const)] as const;
export type CodeColor = (typeof CODE_COLORS)[number];
export type TerminalColor = (typeof TERMINAL_COLORS)[number];
export const codeVar = (name: CodeColor) => `--av-code-${name}`;
export const ansiVar = (name: TerminalColor) => `--av-ansi-${name}`;

/** O que um `theme.json` traz. */
export interface ThemeParts {
  colors: ThemeColors;
  code?: ThemeColors | undefined;
  terminal?: ThemeColors | undefined;
  /** O estilo que ele sugere (`lib/theme-style.ts`), ainda sem conferir. */
  style?: Readonly<Record<string, string | undefined>> | undefined;
}

const COLOR = /^oklch\([\d.]{1,8} [\d.]{1,8} [\d.]{1,8}\)$/;

function pairVars(colors: ThemeColors, names: Iterable<readonly [name: string, variable: string]>): Record<string, string> | null {
  const vars: Record<string, string> = {};
  for (const [name, variable] of names) {
    const pair = colors?.[name];
    if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((color) => COLOR.test(color))) return null;
    vars[variable] = `light-dark(${pair[0]}, ${pair[1]})`;
  }
  return vars;
}

/** As variáveis do tema, ou `null` se falta uma cor ou alguma não está no formato. */
export const themeVars = (colors: ThemeColors) => pairVars(colors, Object.entries(THEME_VARS));
export const codeVars = (colors: ThemeColors) => pairVars(colors, CODE_COLORS.map((name) => [name, codeVar(name)]));
export const terminalVars = (colors: ThemeColors) => pairVars(colors, TERMINAL_COLORS.map((name) => [name, ansiVar(name)]));

/** Um tema inteiro, com todas as cores no formato. */
export function isTheme(value: unknown): value is ThemeParts {
  const theme = value as Partial<ThemeParts> | null;
  return !!theme && typeof theme === "object" && !!theme.colors && themeVars(theme.colors) !== null
    && (theme.code == null || codeVars(theme.code) !== null) && (theme.terminal == null || terminalVars(theme.terminal) !== null);
}

/** As cores direto num elemento, para a prévia de um tema que não está em uso. */
export const themeStyle = (colors: ThemeColors) => (themeVars(colors) ?? {}) as CSSProperties;

/** Cores escritas em `#rrggbb`, no formato dos temas. */
export const hexPairs = (colors: Record<string, readonly [light: string, dark: string]>): ThemeColors =>
  Object.fromEntries(Object.entries(colors).map(([name, [light, dark]]) => [name, [hexToOklch(light), hexToOklch(dark)] as const]));

export interface PackageTheme extends ThemeParts {
  id: string;
}

/** Os mesmos seletores dos temas do app: a página inteira e a miniatura das Configurações. */
export function themeCss(themes: readonly PackageTheme[]): string {
  return themes.flatMap(({ id, colors }) => {
    const vars = themeVars(colors);
    return vars ? [`:root[data-av-preset="${id}"],[data-av-preview="${id}"]{${Object.entries(vars).map(([name, value]) => `${name}:${value}`).join(";")}}`] : [];
  }).join("\n");
}

const STYLE_ID = "av-package-themes";
const OWN_ID = "av-own-look";
/** O tema em uso, para o script de abertura. */
export const BOOT_THEME = "av.theme";

/** Põe os temas na página. O script de abertura cria o mesmo elemento, e aqui ele é reaproveitado. */
export const applyPackageThemes = (css: string) => applyStyle(STYLE_ID, css);

/** Os temas da pessoa e as cores do código e do terminal em uso. O atributo avisa quem desenha fora do CSS (`lib/appearance.ts`). */
export function applyOwnLook(css: string) {
  applyStyle(OWN_ID, css);
  let hash = 0;
  for (let i = 0; i < css.length; i++) hash = (hash * 31 + css.charCodeAt(i)) | 0;
  document.documentElement.setAttribute("data-av-look", String(hash));
}

function applyStyle(id: string, css: string) {
  let style = document.getElementById(id);
  if (!css && !style) return;
  if (!style) {
    style = document.createElement("style");
    style.id = id;
    document.head.append(style);
  }
  if (style.textContent !== css) style.textContent = css;
}

export function saveBootTheme(theme: PackageTheme | null) {
  try {
    if (theme) localStorage.setItem(BOOT_THEME, JSON.stringify({ id: theme.id, colors: theme.colors }));
    else localStorage.removeItem(BOOT_THEME);
  } catch {
    // Sem espaço: o tema vale agora e só não entra antes da primeira pintura.
  }
}

/** `oklch(0.968 0.009 240)` do que o navegador calculou, com a precisão dos temas da loja. */
export function roundedColor(computed: string): string {
  const numbers = /^oklch\((\S+) (\S+) ([^\s)/]+)/.exec(computed)?.slice(1) ?? [];
  // `none` é o canal que não muda a cor: o matiz de um cinza.
  const [l = 0, c = 0, h = 0] = numbers.map((value) => (value === "none" ? 0 : Number(value)));
  return formatOklch([l, c, h]);
}

/** As cores do app agora, com a cor de destaque escolhida, no formato do `theme.json` da loja. */
export function currentColors(): ThemeColors {
  const probe = document.body.appendChild(document.createElement("span"));
  const read = (variable: string, scheme: "light" | "dark") => {
    probe.style.colorScheme = scheme;
    probe.style.color = `oklch(from var(${variable}) l c h)`;
    return roundedColor(getComputedStyle(probe).color);
  };
  const used: Record<string, string> = { ...THEME_VARS, primary: "--ui-primary", "primary-foreground": "--ui-primary-foreground", ring: "--ui-ring" };
  try {
    return Object.fromEntries(Object.entries(used).map(([name, variable]) => [name, [read(variable, "light"), read(variable, "dark")]]));
  } finally {
    probe.remove();
  }
}

/** O texto de um `theme.json`, com uma cor por linha. */
export function themeFile({ colors, code, terminal, style }: ThemeParts): string {
  const block = (name: string, lines: string[]) => `  "${name}": {\n${lines.map((line) => `    ${line}`).join(",\n")}\n  }`;
  const pairs = (colors: ThemeColors) => Object.entries(colors).map(([name, [light, dark]]) => `"${name}": ["${light}", "${dark}"]`);
  const parts = [
    block("colors", pairs(colors)),
    ...(code ? [block("code", pairs(code))] : []),
    ...(terminal ? [block("terminal", pairs(terminal))] : []),
    ...(style ? [block("style", Object.entries(style).map(([key, value]) => `"${key}": "${value}"`))] : []),
  ];
  return `{\n${parts.join(",\n")}\n}\n`;
}
