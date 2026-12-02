import { readFileSync } from "node:fs";
import { PRESETS, type Preset } from "@/lib/user-settings";

/**
 * Lê as cores dos temas direto do CSS, para os testes de contraste refazerem as contas que o navegador faz.
 * Entende o que os temas usam: blocos `:root[data-av-preset="x"]` sem regras aninhadas, `var()` com ou sem
 * reserva, `light-dark()` e `oklch(L C H)`. Cor com alfa (o Vidro) não tem contraste fixo e dá erro.
 */

// O vitest roda com a raiz em `app/`.
const FILES = ["src/index.css", "src/styles/pixel.css", "src/styles/studio.css", "src/styles/metro.css"].map((file) =>
  readFileSync(file, "utf8"),
);

/** Declarações `--x: valor;` de todos os blocos folha (sem `{` dentro) cujo seletor casa com `matches`. */
function declarations(matches: (selector: string) => boolean): Map<string, string> {
  const found = new Map<string, string>();
  for (const css of FILES) {
    for (const [, selector, body] of css.matchAll(/([^{}]*)\{([^{}]*)\}/g)) {
      const clean = selector!.replace(/\/\*[\s\S]*?\*\//g, "").trim();
      if (!matches(clean)) continue;
      for (const [, name, value] of body!.matchAll(/--([\w-]+):\s*([^;]+);/g)) found.set(name!, value!.trim());
    }
  }
  return found;
}

/** O que vale em todo tema: o `:root` e o Grafite, que é o padrão. */
const BASE = declarations((s) => s === ":root" || s.startsWith(":root,"));
const THEME = new Map<Preset, Map<string, string>>(
  PRESETS.map((p) => [p, declarations((s) => s.split(",").some((part) => part.includes(`[data-av-preset="${p}"]`) && !part.includes(" ")))]),
);

export type Mode = 0 | 1;
export const MODES = [["claro", 0], ["escuro", 1]] as const;

/** Divide `a, b` só nas vírgulas de fora dos parênteses. */
function args(text: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "(") depth++;
    else if (text[i] === ")") depth--;
    else if (text[i] === "," && depth === 0) {
      out.push(text.slice(start, i).trim());
      start = i + 1;
    }
  }
  out.push(text.slice(start).trim());
  return out;
}

/** Valor de um token no tema e no modo, já resolvido até `oklch(L C H)`; `undefined` se o tema o apaga (`initial`). */
export function token(preset: Preset, name: string, mode: Mode, extra?: Map<string, string>): string | undefined {
  const raw = extra?.get(name) ?? THEME.get(preset)!.get(name) ?? BASE.get(name);
  if (raw === undefined) throw new Error(`--${name} não existe`);
  return resolve(preset, raw, mode, extra);
}

function resolve(preset: Preset, value: string, mode: Mode, extra?: Map<string, string>): string | undefined {
  if (value === "initial") return undefined;
  if (/^oklch\([\d.]+ [\d.]+ [\d.]+\)$/.test(value)) return value;
  const call = value.match(/^([\w-]+)\((.*)\)$/s);
  if (call?.[1] === "light-dark") return resolve(preset, args(call[2]!)[mode]!, mode, extra);
  if (call?.[1] === "var") {
    const [name, fallback] = args(call[2]!);
    const found = token(preset, name!.replace(/^--/, ""), mode, extra);
    return found ?? (fallback ? resolve(preset, fallback, mode, extra) : undefined);
  }
  throw new Error(`valor que o teste não sabe ler: ${value}`);
}

type Oklch = [number, number, number];
const parse = (color: string): Oklch => color.match(/^oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)$/)!.slice(1).map(Number) as Oklch;
const format = ([l, c, h]: Oklch) => `oklch(${l.toFixed(4)} ${c.toFixed(4)} ${h.toFixed(2)})`;

/** `color-mix(in oklch, a share, b)`: luminosidade e croma lineares; o matiz de uma cor sem croma não conta. */
export function mix(a: string, share: number, b: string): string {
  const [la, ca, ha] = parse(a);
  const [lb, cb, hb] = parse(b);
  let h: number;
  if (ca < 1e-4) h = hb;
  else if (cb < 1e-4) h = ha;
  else {
    let delta = hb - ha;
    if (delta > 180) delta -= 360;
    if (delta < -180) delta += 360;
    h = (ha + delta * (1 - share) + 360) % 360;
  }
  return format([la * share + lb * (1 - share), ca * share + cb * (1 - share), h]);
}

/**
 * O tom do destaque sobre um fundo, como em `styles/accent.css`: o fundo entra sem croma, o croma da mistura é
 * multiplicado por `boost` até um teto.
 */
export function tint(primary: string, base: string, share: number, boost: number, cap: number): string {
  const [l] = parse(base);
  const [ml, mc, mh] = parse(mix(primary, share, `oklch(${l} 0 0)`));
  return format([ml, Math.min(mc * boost, cap), mh]);
}

export const WHITE = "oklch(1 0 0)";
