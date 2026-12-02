import { expect, test } from "vitest";
import { STATE_GAP, STATE_HUES, projectColor, projectHue } from "@/lib/project-color";
import { contrast } from "@/test/contrast";
import { MODES, token } from "@/test/theme-tokens";

const distance = (a: number, b: number) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));

test("a cor do projeto sai do nome, é sempre a mesma e nunca parece uma cor de estado", () => {
  expect(projectColor("agent-vision")).toBe(projectColor("agent-vision"));
  const hues = Array.from({ length: 2000 }, (_, i) => projectHue(`projeto-${i}`));
  for (const hue of hues) {
    for (const state of STATE_HUES) expect(distance(hue, state)).toBeGreaterThanOrEqual(STATE_GAP);
  }
  // Espalhada: as três faixas permitidas recebem projetos.
  expect(new Set(hues.map((h) => (h < 130 ? "a" : h < 225 ? "b" : "c")))).toEqual(new Set(["a", "b", "c"]));
  // O texto escuro por cima (o selo do Metrô) é legível em toda cor possível.
  for (const hue of new Set(hues)) expect(contrast("oklch(0.2 0.02 265)", `oklch(0.68 0.15 ${hue})`)).toBeGreaterThanOrEqual(4.5);
});

test("os matizes de estado do código acompanham os tokens --running, --completed e --failed", () => {
  for (const [, mode] of MODES) {
    ["failed", "completed", "running"].forEach((name, i) => {
      const hue = Number(token("graphite", name, mode)!.match(/oklch\([\d.]+ [\d.]+ ([\d.]+)\)/)![1]);
      expect(distance(hue, STATE_HUES[i]!)).toBeLessThanOrEqual(5);
    });
  }
});
