import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { APP_CHART, CHART_PALETTES, chartColors, isChartChoice } from "./chart-palettes";
import { contrast, oklchToHex } from "./oklch";
import { PALETTES } from "./palettes";
import { ownLookCss } from "./theme-look";
import { DEFAULT_SETTINGS, parseUserSettings } from "./user-settings";

type Triple = [number, number, number];
// Como quem é daltônico vê cada cor (Machado, Oliveira e Fernandes, 2009), sobre o RGB linear.
const VISION: Record<string, Triple[]> = {
  comum: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  protanopia: [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
  deuteranopia: [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.01182, 0.04294, 0.968881]],
};
const lab = (color: string, vision: string): Triple => {
  const rgb = [1, 3, 5].map((at) => parseInt(oklchToHex(color).slice(at, at + 2), 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  const [r, g, b] = VISION[vision]!.map((row) => Math.min(1, Math.max(0, row.reduce((sum, k, i) => sum + k * rgb[i]!, 0)))) as Triple;
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
};
const distance = (a: string, b: string, vision: string) => {
  const [x, y] = [lab(a, vision), lab(b, vision)];
  return 100 * Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]);
};
/** As vizinhas na pilha, a volta da última para a primeira, e a da barra de tokens, que vai da quarta para a primeira. */
const PAIRS = [[0, 1], [1, 2], [2, 3], [3, 4], [4, 5], [5, 0], [3, 0]] as const;

test.each(Object.entries(CHART_PALETTES))("na paleta %s, as vizinhas se distinguem e todas aparecem no fundo", (name, palette) => {
  for (const mode of [0, 1] as const) {
    const colors = palette.map((pair) => pair[mode]);
    const surface = mode === 0 ? "oklch(1 0 0)" : "oklch(0.213 0 0)";
    // Um tom pastel some com 3:1 no branco: ali basta ver a barra, e a legenda traz os nomes e os números.
    const least = name === "pastel" && mode === 0 ? 2 : 3;
    for (const color of colors) expect(contrast(color, surface), color).toBeGreaterThanOrEqual(least);
    for (const [a, b] of PAIRS) {
      expect(distance(colors[a]!, colors[b]!, "comum"), `${a} e ${b}`).toBeGreaterThanOrEqual(15);
      for (const vision of ["protanopia", "deuteranopia"]) expect(distance(colors[a]!, colors[b]!, vision), `${a} e ${b}, ${vision}`).toBeGreaterThanOrEqual(8);
    }
  }
});

test("a paleta do app é a mesma do index.css", () => {
  const css = readFileSync("src/index.css", "utf8");
  APP_CHART.forEach((color, i) => expect(css).toContain(`--chart-${i + 1}: var(--av-chart-${i + 1}, ${color});`));
});

test("os gráficos seguem o app, uma paleta, o destaque ou as cores de um tema", () => {
  const from = (patch: object, themes: Parameters<typeof chartColors>[1] = []) => chartColors({ ...DEFAULT_SETTINGS, ...patch }, themes);
  const blue = `light-dark(${PALETTES.nord.terminal.blue.join(", ")})`;
  expect(from({})).toBeNull();
  expect(from({ preset: "nord" })).toBeNull();
  expect(from({ preset: "nord", chartColors: "theme" })![0]).toBe(blue);
  expect(from({ chartColors: "nord" })![0]).toBe(blue);
  // Um tema sem cores de terminal, ou que não existe mais, fica com as do app.
  expect(from({ chartColors: "theme" })).toBeNull();
  expect(from({ chartColors: "my:sumiu" })).toBeNull();
  expect(from({ chartColors: "my:abc" }, [{ id: "my:abc", terminal: PALETTES.nord.terminal }])![0]).toBe(blue);
  expect(from({ chartColors: "accent" })![0]).toBe("var(--ui-primary)");
  for (const choice of ["ocean", "sunset", "pastel", "accent", "nord"]) expect(new Set(from({ chartColors: choice })).size).toBe(6);
  expect(ownLookCss({ ...DEFAULT_SETTINGS, chartColors: "nord" }, [])).toContain(`--av-chart-1:${blue}`);
});

test("das preferências só entra uma escolha conhecida", () => {
  expect(parseUserSettings({ chartColors: "sunset" }).chartColors).toBe("sunset");
  expect(parseUserSettings({ chartColors: "red;}" }).chartColors).toBe("app");
  expect(isChartChoice("toString")).toBe(false);
});
