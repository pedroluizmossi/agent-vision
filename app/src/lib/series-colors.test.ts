import { readFileSync } from "node:fs";
import { expect, test } from "vitest";

// O vitest roda com a raiz em `app/`.
const css = readFileSync("src/index.css", "utf8");

test("as cores das séries ficam longe das cores de estado e entre si", () => {
  // Matizes de `light-dark(oklch(L C H), oklch(L C H))` de um token.
  const hues = (token: string) => {
    const line = css.match(new RegExp(`--${token}:\\s*light-dark\\(([^;]+)\\);`))?.[1];
    if (!line) throw new Error(`token --${token} não encontrado`);
    return [...line.matchAll(/oklch\([\d.]+ [\d.]+ ([\d.]+)\)/g)].map((m) => Number(m[1]));
  };
  const distance = (a: number, b: number) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));
  const series = [1, 2, 3, 4, 5].map((n) => hues(`series-${n}`));
  const statuses = ["running", "completed", "failed"].map(hues);
  for (const theme of [0, 1]) {
    for (const s of series) {
      for (const status of statuses) expect(distance(s[theme]!, status[theme]!)).toBeGreaterThanOrEqual(25);
    }
    for (const [i, a] of series.entries()) {
      for (const b of series.slice(i + 1)) expect(distance(a[theme]!, b[theme]!)).toBeGreaterThanOrEqual(30);
    }
  }
});
