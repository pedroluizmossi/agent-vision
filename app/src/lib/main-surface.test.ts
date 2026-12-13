import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { contrast } from "@/test/contrast";
import { hexColor, MAIN_SURFACES, relativeLuminance, surfaceTone } from "./main-surface";

const css = readFileSync("src/styles/main-surface.css", "utf8");
const BUILTIN = MAIN_SURFACES.filter((s) => s !== "theme" && s !== "custom");
const MODES = [["claro", 0], ["escuro", 1]] as const;

function blockOf(surface: string): string {
  const match = css.match(new RegExp(`\\[data-av-main-preview="${surface}"\\]\\s*\\{([^}]+)\\}`));
  if (!match) throw new Error(`bloco não encontrado para ${surface}`);
  return match[1]!;
}

function colorOf(block: string, token: string, mode: 0 | 1): string {
  const pair = block.match(new RegExp(`--${token}:\\s*light-dark\\((oklch\\([^)]+\\)),\\s*(oklch\\([^)]+\\))\\)`));
  if (!pair) throw new Error(`--${token} ausente ou fora do formato light-dark(oklch(), oklch())`);
  return pair[mode + 1]!;
}

test("hexColor normaliza #rgb e #rrggbb e recusa texto inválido", () => {
  expect(hexColor("#141923")).toBe("#141923");
  expect(hexColor("  #AbC  ")).toBe("#aabbcc");
  expect(hexColor("0f172a")).toBe("#0f172a");
  for (const bad of ["", "red", "#12345", "#1234567", "rgb(0,0,0)", "#123; color: red", null, 42]) {
    expect(hexColor(bad)).toBe("");
  }
});

test("surfaceTone escolhe dark para fundos escuros e light para fundos claros", () => {
  expect(surfaceTone("#000000")).toBe("dark");
  expect(surfaceTone("#141923")).toBe("dark");
  expect(surfaceTone("#1e293b")).toBe("dark");
  expect(surfaceTone("#475569")).toBe("dark");
  expect(surfaceTone("#ffffff")).toBe("light");
  expect(surfaceTone("#f5f0e6")).toBe("light");
  expect(surfaceTone("#cbd5e1")).toBe("light");
  expect(relativeLuminance("#ffffff")).toBeCloseTo(1, 3);
  expect(relativeLuminance("#000000")).toBe(0);
});

describe.each(BUILTIN)("superfície central %s", (surface) => {
  const block = blockOf(surface);

  test.each(MODES)("no modo %s, texto e texto secundário passam de 4,5:1 em todo fundo", (_, mode) => {
    const low: string[] = [];
    for (const text of ["ui-foreground", "ui-muted-foreground"]) {
      for (const face of ["ui-background", "av-surface", "ui-muted"]) {
        const ratio = contrast(colorOf(block, text, mode), colorOf(block, face, mode));
        if (ratio < 4.5) low.push(`${text} sobre ${face}: ${ratio.toFixed(2)}`);
      }
    }
    expect(low).toEqual([]);
  });

  test.each(MODES)("no modo %s, borda de campo passa de 3:1", (_, mode) => {
    for (const face of ["ui-background", "av-surface"]) {
      expect(contrast(colorOf(block, "ui-input", mode), colorOf(block, face, mode)), `ui-input sobre ${face}`).toBeGreaterThanOrEqual(3);
    }
  });
});
