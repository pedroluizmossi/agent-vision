import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { contrast } from "@/test/contrast";
import { MODES as TOKEN_MODES, WHITE, mix, tint, token, type Mode } from "@/test/theme-tokens";
import { PALETTES, PALETTE_NAMES } from "@/lib/palettes";
import { themeProblems } from "@/lib/theme-check";
import { ACCENTS, PRESETS, type Preset } from "@/lib/user-settings";

// O vitest roda com a raiz em `app/`.
const app = readFileSync("src/index.css", "utf8");

/** Os temas com arquivo próprio, que redefinem estados e marcas: cada um com os fundos onde há texto. */
const THEMES = [
  {
    name: "Pixel",
    file: "pixel.css",
    faces: ["av-px-button", "av-px-button-hover"],
    /** Traços que precisam de 3:1 para serem vistos: o contorno das peças. */
    strokes: ["av-px-ink"],
    /** Pares de texto sobre fundo que só existem no tema. */
    pairs: [] as [string, string][],
  },
  {
    name: "Estúdio",
    file: "studio.css",
    faces: ["av-st-key", "av-st-key-hover"],
    strokes: [],
    pairs: [["av-st-display", "av-surface"], ["av-st-display", "ui-muted"]] as [string, string][],
  },
  {
    name: "Metrô",
    file: "metro.css",
    faces: [],
    strokes: [],
    pairs: [["av-mt-sign-foreground", "av-mt-sign"]] as [string, string][],
  },
];

const TEXT = [
  "ui-foreground", "ui-muted-foreground", "av-preset-primary",
  "running", "completed", "failed", "cancelled", "waiting", "blocked", "queued", "preparing",
  ...["anthropic", "openai", "google", "mistral", "deepseek", "meta", "openrouter", "groq", "cerebras", "github", "amazon", "azure", "omp"]
    .map((brand) => `brand-${brand}`),
];
const MODES = [["claro", 0], ["escuro", 1]] as const;

describe.each(THEMES)("tema $name", ({ file, faces, strokes, pairs }) => {
  const css = readFileSync(`src/styles/${file}`, "utf8");

  /** Cor de um token no tema (0: claro, 1: escuro); o que ele não define vem do `index.css`. */
  function color(token: string, mode: 0 | 1): string {
    const find = (source: string) => source.match(new RegExp(`--${token}:\\s*([^;]+);`))?.[1]?.trim();
    const value = find(css) ?? find(app);
    if (value?.startsWith("oklch(")) return value;
    const pair = value?.match(/^light-dark\((oklch\([^)]+\)), (oklch\([^)]+\))\)$/);
    if (!pair) throw new Error(`--${token} sem oklch() ou light-dark(oklch(), oklch()): ${value}`);
    return pair[mode + 1]!;
  }

  test.each(MODES)("no modo %s, todo texto passa de 4,5:1 em todo fundo", (_, mode) => {
    const all = ["ui-background", "av-surface", "ui-muted", ...faces];
    const low = [
      ...TEXT.flatMap((text) => all.map((face) => [text, face] as const)),
      ["av-preset-primary-foreground", "av-preset-primary"] as const,
      ...pairs,
    ]
      .map(([text, face]) => [text, face, contrast(color(text, mode), color(face, mode))] as const)
      .filter(([, , ratio]) => ratio < 4.5)
      .map(([text, face, ratio]) => `${text} sobre ${face}: ${ratio.toFixed(2)}`);
    expect(low).toEqual([]);
  });

  test.each(MODES)("no modo %s, borda de campo e traços passam de 3:1", (_, mode) => {
    for (const face of ["ui-background", "av-surface", "ui-muted"]) {
      expect(contrast(color("ui-input", mode), color(face, mode)), `ui-input sobre ${face}`).toBeGreaterThanOrEqual(3);
    }
    for (const stroke of strokes) {
      for (const face of ["ui-background", "av-surface"]) {
        expect(contrast(color(stroke, mode), color(face, mode)), `${stroke} sobre ${face}`).toBeGreaterThanOrEqual(3);
      }
    }
  });
});

/** Temas com fundo opaco: no Vidro o fundo é translúcido sobre um papel de parede, sem contraste fixo. */
const OPAQUE = PRESETS.filter((p) => !p.startsWith("glass"));
const ACCENT_COLORS = ACCENTS.map((a) => (a === "preset" ? "av-preset-primary" : `av-accent-${a}`));
const READING = ["ui-foreground", "ui-muted-foreground"];

/** O fundo do tema: os blocos (`--av-surface`), ou a página quando o tema não tem bloco próprio. */
const surfaceOf = (preset: Preset, mode: Mode) => token(preset, "av-surface", mode) ?? token(preset, "ui-background", mode)!;

test("o tom de fundo do destaque no CSS é o mesmo que o teste confere", () => {
  const css = readFileSync("src/styles/accent.css", "utf8");
  const fills = [...css.matchAll(/var\(--ui-primary\) (\d+)%, oklch\(from var\(--(?!ui-border)[^\n]+\n\s*l min\(calc\(c \* ([\d.]+)\), ([\d.]+)\)/g)]
    .map(([, share, boost, cap]) => `${share}% ×${boost} ≤${cap}`);
  expect(fills.length).toBeGreaterThanOrEqual(4);
  expect(new Set(fills)).toEqual(new Set(["5% ×1.3 ≤0.045", "10% ×1.5 ≤0.07"]));
});

// Os tons de `styles/accent.css`: 5% em superfícies grandes (`blocks`/`chrome`) e 10% em `selection`.
test.each(TOKEN_MODES)("no modo %s, o destaque nos blocos, na seleção e no cabeçalho deixa o texto acima de 4,5:1", (_, mode) => {
  const low: string[] = [];
  for (const preset of OPAQUE) {
    for (const base of [surfaceOf(preset, mode), token(preset, "ui-background", mode)!]) {
      for (const accent of ACCENT_COLORS) {
        for (const [share, boost, cap] of [[0.05, 1.3, 0.045], [0.1, 1.5, 0.07]] as const) {
          const fill = tint(token(preset, accent, mode)!, base, share, boost, cap);
          for (const text of READING) {
            const ratio = contrast(token(preset, text, mode)!, fill);
            if (ratio < 4.5) low.push(`${preset}, ${accent} (${share * 100}%): ${text} ${ratio.toFixed(2)}`);
          }
        }
      }
    }
  }
  expect(low).toEqual([]);
});

// As faces de `styles/shapes.css`, com as cores do Pixel e do Estúdio quando o tema as traz e a reserva tirada da
// paleta nos outros.
test.each(TOKEN_MODES)("no modo %s, o texto passa de 4,5:1 nas teclas das formas Pixel e Relevo, em todo tema", (_, mode) => {
  const low: string[] = [];
  for (const preset of OPAQUE) {
    const own = (name: string) => (preset === "pixel" || preset === "studio" ? token(preset, name, mode) : undefined);
    const fg = token(preset, "ui-foreground", mode)!;
    const muted = token(preset, "ui-muted", mode)!;
    const lift = mode === 0 ? WHITE : fg;
    const faces = {
      pixel: preset === "pixel" ? own("av-px-button")! : muted,
      "pixel, hover": preset === "pixel" ? own("av-px-button-hover")! : mix(muted, 0.94, fg),
      relevo: preset === "studio" ? own("av-st-key")! : mix(surfaceOf(preset, mode), 0.93, lift),
      "relevo, hover": preset === "studio" ? own("av-st-key-hover")! : mix(surfaceOf(preset, mode), 0.86, lift),
    };
    for (const [face, color] of Object.entries(faces)) {
      for (const text of READING) {
        const ratio = contrast(token(preset, text, mode)!, color);
        if (ratio < 4.5) low.push(`${preset}, ${face}: ${text} ${ratio.toFixed(2)}`);
      }
    }
    const ink = preset === "pixel" ? own("av-px-ink")! : mix(fg, 0.7, token(preset, "ui-background", mode)!);
    for (const base of [surfaceOf(preset, mode), token(preset, "ui-background", mode)!]) {
      if (contrast(ink, base) < 3) low.push(`${preset}: contorno ${contrast(ink, base).toFixed(2)}`);
    }
  }
  expect(low).toEqual([]);
});

test("as paletas do app têm contraste com os fundos do tema de onde saíram", () => {
  const names = { background: "ui-background", foreground: "ui-foreground", muted: "ui-muted", "muted-foreground": "ui-muted-foreground", border: "ui-border",
    input: "ui-input", surface: "av-surface", primary: "av-preset-primary", "primary-foreground": "av-preset-primary-foreground", ring: "av-preset-ring" };
  for (const palette of PALETTE_NAMES) {
    const colors = Object.fromEntries(Object.entries(names).map(([name, variable]) => [name, [token(palette, variable, 0)!, token(palette, variable, 1)!] as const]));
    expect(themeProblems({ colors, ...PALETTES[palette] }).filter(({ part }) => part !== "colors"), palette).toEqual([]);
  }
});
