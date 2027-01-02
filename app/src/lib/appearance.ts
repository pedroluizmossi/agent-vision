// Aparência do app vista por componentes que desenham fora do CSS (terminal, editor de código):
// tema, cor de destaque, fontes e tamanhos. Quando mudam, eles se redesenham.

const DARK = "(prefers-color-scheme: dark)";
const ATTRIBUTES = ["data-av-preset", "data-av-look", "data-av-accent", "data-av-main-surface", "data-av-main-tone", "data-av-code-size", "data-av-code-font", "data-av-ui-font", "data-av-font-size"];
/** As fontes instaladas ficam em variáveis do `style` do `<html>` (`INSTALLED_FONTS`). */
const INSTALLED = ["--av-installed-code", "--av-installed-ui"];
const MAIN_BG = "--av-main-bg";

export function currentAppearance() {
  const root = document.documentElement;
  const theme = root.dataset.avTheme;
  const scheme = theme === "light" || theme === "dark" ? theme : matchMedia(DARK).matches ? "dark" : "light";
  return [
    scheme,
    ...ATTRIBUTES.map((name) => root.getAttribute(name)),
    ...INSTALLED.map((name) => root.style.getPropertyValue(name)),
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
// O navegador converte para sRGB pelo `color-mix` e devolve a cor calculada em texto. Ler o pixel de um
// canvas (`getImageData`) fica só de reserva: o Brave e outros navegadores com proteção contra fingerprinting
// devolvem pixels vazios ou alterados, e o texto do terminal saía preto no fundo escuro.
export function colorResolver(el: HTMLElement) {
  const probe = document.createElement("span");
  el.append(probe);
  let canvas: CanvasRenderingContext2D | null | undefined;
  const hex = (n: number) => n.toString(16).padStart(2, "0");
  const pixel = (color: string): [number, number, number] => {
    canvas ??= document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    if (!canvas) return [0, 0, 0];
    canvas.clearRect(0, 0, 1, 1);
    canvas.fillStyle = color;
    canvas.fillRect(0, 0, 1, 1);
    const [r, g, b] = canvas.getImageData(0, 0, 1, 1).data;
    return [r, g, b];
  };
  return {
    resolve(token: string): ResolvedColor {
      probe.style.color = `color-mix(in srgb, var(${token}) 100%, var(${token}))`;
      const computed = getComputedStyle(probe).color;
      probe.style.color = `var(${token})`;
      const [r, g, b] = parseSrgb(computed) ?? pixel(getComputedStyle(probe).color);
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

/** `rgb(r, g, b)`/`rgba(...)` ou `color(srgb r g b)` (0 a 1), como o navegador devolve a cor calculada. */
export function parseSrgb(color: string): [number, number, number] | null {
  const byte = (n: number) => Math.max(0, Math.min(255, Math.round(n)));
  const srgb = /^color\(srgb\s+([\d.e+-]+)\s+([\d.e+-]+)\s+([\d.e+-]+)/i.exec(color.trim());
  if (srgb) return [byte(+srgb[1] * 255), byte(+srgb[2] * 255), byte(+srgb[3] * 255)];
  const rgb = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)/i.exec(color.trim());
  if (rgb) return [byte(+rgb[1]), byte(+rgb[2]), byte(+rgb[3])];
  return null;
}

export function codeFont(el: HTMLElement = document.documentElement) {
  const style = getComputedStyle(el);
  return {
    fontFamily: style.getPropertyValue("--ui-font-mono").trim() || "monospace",
    fontSize: parseFloat(style.getPropertyValue("--av-code-font-size")) || 13,
  };
}
