import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { contrast } from "@/test/contrast";

// O vitest roda com a raiz em `app/`.
const app = readFileSync("src/index.css", "utf8");
const pixel = readFileSync("src/styles/pixel.css", "utf8");

/** Cor de um token no tema Pixel (0: claro, 1: escuro); o que ele não define vem do `index.css`. */
function color(token: string, mode: 0 | 1): string {
  const find = (css: string) => css.match(new RegExp(`--${token}:\\s*([^;]+);`))?.[1]?.trim();
  const value = find(pixel) ?? find(app);
  const pair = value?.match(/^light-dark\((oklch\([^)]+\)), (oklch\([^)]+\))\)$/);
  if (!pair) throw new Error(`--${token} sem light-dark(oklch(), oklch()): ${value}`);
  return pair[mode + 1]!;
}

const FACES = ["ui-background", "av-surface", "ui-muted", "av-px-button", "av-px-button-hover"];
const TEXT = [
  "ui-foreground", "ui-muted-foreground", "av-preset-primary",
  "running", "completed", "failed", "cancelled", "waiting", "blocked", "queued", "preparing",
  ...["anthropic", "openai", "google", "mistral", "deepseek", "meta", "openrouter", "groq", "cerebras", "github", "amazon", "azure", "omp"]
    .map((brand) => `brand-${brand}`),
];

test.each([["claro", 0], ["escuro", 1]] as const)("no Pixel %s, todo texto passa de 4,5:1 em todo fundo", (_, mode) => {
  const low = TEXT.flatMap((text) => FACES.map((face) => [text, face, contrast(color(text, mode), color(face, mode))] as const))
    .filter(([, , ratio]) => ratio < 4.5)
    .map(([text, face, ratio]) => `${text} sobre ${face}: ${ratio.toFixed(2)}`);
  expect(low).toEqual([]);
  expect(contrast(color("av-preset-primary-foreground", mode), color("av-preset-primary", mode))).toBeGreaterThanOrEqual(4.5);
});

test.each([["claro", 0], ["escuro", 1]] as const)("no Pixel %s, contorno e borda de campo passam de 3:1", (_, mode) => {
  for (const face of ["ui-background", "av-surface", "ui-muted"]) {
    expect(contrast(color("ui-input", mode), color(face, mode)), `ui-input sobre ${face}`).toBeGreaterThanOrEqual(3);
  }
  for (const face of ["ui-background", "av-surface"]) {
    expect(contrast(color("av-px-ink", mode), color(face, mode)), `contorno sobre ${face}`).toBeGreaterThanOrEqual(3);
  }
});
