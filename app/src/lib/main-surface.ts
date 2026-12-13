/**
 * Cor independente da área central (`[data-workbench-main]`), separada do tema global (cabeçalho e laterais).
 * As opções prontas seguem o modo claro/escuro em `styles/main-surface.css`; "custom" usa a cor hex escolhida
 * pelo usuário e decide o tom (`dark`/`light`) pela luminância relativa WCAG para manter o texto legível.
 */

export const MAIN_SURFACES = [
  "theme",
  "deep",
  "slate",
  "navy",
  "forest",
  "warm",
  "plum",
  "rose",
  "custom",
] as const;

export type MainSurface = (typeof MAIN_SURFACES)[number];

/** Cor inicial ao escolher "Personalizada" pela primeira vez. */
export const DEFAULT_MAIN_SURFACE_COLOR = "#141923";

/**
 * Normaliza uma cor hex (`#rgb` ou `#rrggbb`, com ou sem `#`) para `#rrggbb` em minúsculas.
 * Qualquer outro texto vira vazio — o valor vai numa variável CSS (`--av-main-bg`).
 */
export function hexColor(value: unknown): string {
  if (typeof value !== "string") return "";
  const raw = value.trim().replace(/^#/, "");
  if (/^[0-9a-f]{6}$/i.test(raw)) return `#${raw.toLowerCase()}`;
  if (/^[0-9a-f]{3}$/i.test(raw)) {
    const [r, g, b] = raw.toLowerCase();
    return `#${r}${r}${g}${g}${b}${b}`;
  }
  return "";
}

/** Luminância relativa WCAG (0 a 1) de uma cor `#rrggbb`. */
export function relativeLuminance(hex: string): number {
  const clean = hexColor(hex);
  if (!clean) return 0;
  const channel = (offset: number) => {
    const s = parseInt(clean.slice(offset, offset + 2), 16) / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

/**
 * Decide se o fundo personalizado pede texto claro (`dark`) ou escuro (`light`).
 * O corte 0,32 garante contraste mínimo > 4,5:1 tanto para branco quanto para texto escuro.
 */
export function surfaceTone(hex: string): "dark" | "light" {
  return relativeLuminance(hex) > 0.32 ? "light" : "dark";
}
