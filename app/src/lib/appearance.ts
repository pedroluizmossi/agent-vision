// Aparência do app vista por componentes que desenham fora do CSS (terminal, editor de código):
// tema, cor de destaque, fonte e tamanho da fonte de código. Quando mudam, eles se redesenham.

const DARK = "(prefers-color-scheme: dark)";
const ATTRIBUTES = ["data-av-preset", "data-av-accent", "data-av-main-surface", "data-av-main-tone", "data-av-code-size", "data-av-code-font"];
/** A fonte de código instalada fica numa variável do `style` do `<html>` (`INSTALLED_FONTS`). */
const INSTALLED_CODE = "--av-installed-code";
const MAIN_BG = "--av-main-bg";

export function currentAppearance() {
  const root = document.documentElement;
  const theme = root.dataset.avTheme;
  const scheme = theme === "light" || theme === "dark" ? theme : matchMedia(DARK).matches ? "dark" : "light";
  return [
    scheme,
    ...ATTRIBUTES.map((name) => root.getAttribute(name)),
    root.style.getPropertyValue(INSTALLED_CODE),
    root.style.getPropertyValue(MAIN_BG),
  ].join("|");
}

export function subscribeAppearance(notify: () => void) {
  const media = matchMedia(DARK);
  const observer = new MutationObserver(notify);
  observer.observe(document.documentElement, { attributeFilter: ["data-av-theme", "style", ...ATTRIBUTES] });
  media.addEventListener("change", notify);
  return () => {
    observer.disconnect();
    media.removeEventListener("change", notify);
  };
}

export interface ResolvedColor {
  r: number;
  g: number;
  b: number;
  css: string;
  hex: string;
  luminance: number;
}

// As cores do tema são oklch() dentro de light-dark(); quem desenha em canvas precisa de rgb.
export function colorResolver(el: HTMLElement) {
  const probe = document.createElement("span");
  el.append(probe);
  const canvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
  const hex = (n: number) => n.toString(16).padStart(2, "0");
  return {
    resolve(token: string): ResolvedColor {
      probe.style.color = `var(${token})`;
      canvas.clearRect(0, 0, 1, 1);
      canvas.fillStyle = getComputedStyle(probe).color;
      canvas.fillRect(0, 0, 1, 1);
      const [r, g, b] = canvas.getImageData(0, 0, 1, 1).data;
      return {
        r, g, b,
        css: `rgb(${r}, ${g}, ${b})`,
        hex: `#${hex(r)}${hex(g)}${hex(b)}`,
        luminance: 0.2126 * r + 0.7152 * g + 0.0722 * b,
      };
    },
    done: () => probe.remove(),
  };
}

export function codeFont(el: HTMLElement = document.documentElement) {
  const style = getComputedStyle(el);
  return {
    fontFamily: style.getPropertyValue("--ui-font-mono").trim() || "monospace",
    fontSize: parseFloat(style.getPropertyValue("--av-code-font-size")) || 13,
  };
}
