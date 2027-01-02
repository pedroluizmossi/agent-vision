// A cor dos temas, `oklch(L C H)`, em números: o contraste (WCAG) e a ida e volta para `#rrggbb`, que é como a pessoa a escolhe.

type Triple = [number, number, number];

const FORMAT = /^oklch\(([\d.]{1,8}) ([\d.]{1,8}) ([\d.]{1,8})\)$/;

export function parseOklch(color: string): Triple | null {
  const [l, c, h] = FORMAT.exec(color)?.slice(1).map(Number) ?? [];
  return l! <= 1 && c! <= 0.4 && h! <= 360 ? [l!, c!, h!] : null;
}

const cut = (value: number, digits: number) => String(Number(value.toFixed(digits)));
export const formatOklch = ([l, c, h]: Triple, digits = 3) => `oklch(${cut(l, digits)} ${cut(c, digits)} ${cut(h, digits - 2)})`;

const clip = (value: number) => Math.min(1, Math.max(0, value));

/** sRGB linear, com cada canal cortado na faixa. */
function linear([l, c, h]: Triple): Triple {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const L = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const M = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const S = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    clip(4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S),
    clip(-1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S),
    clip(-0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S),
  ];
}

function read(color: string): Triple {
  const value = parseOklch(color);
  if (!value) throw new Error(`cor fora do formato oklch(L C H): ${color}`);
  return value;
}

function luminance(color: string): number {
  const [r, g, b] = linear(read(color));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Contraste (WCAG) entre duas cores `oklch(L C H)`, de 1 a 21. */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

export function oklchToHex(color: string): string {
  return `#${linear(read(color)).map((v) => Math.round(255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055)).toString(16).padStart(2, "0")).join("")}`;
}

/** `#rrggbb` no formato dos temas, com as quatro casas que ele aceita: com três, a cor voltaria diferente da escolhida. */
export function hexToOklch(hex: string): string {
  const [r, g, b] = [1, 3, 5].map((at) => {
    const v = parseInt(hex.slice(at, at + 2), 16) / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  }) as Triple;
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  const chroma = Math.hypot(A, B);
  // Num cinza o matiz não quer dizer nada, e o arredondamento o faria pular.
  return formatOklch([0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, chroma < 0.0005 ? 0 : chroma, chroma < 0.0005 ? 0 : ((Math.atan2(B, A) * 180) / Math.PI + 360) % 360], 4);
}
