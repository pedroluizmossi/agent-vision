import { expect, test } from "vitest";
import { STATE_GAP, projectColor, projectHue } from "@/lib/project-color";
import { contrast } from "@/test/contrast";

const distance = (a: number, b: number) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));

test("a cor do projeto sai do nome, é sempre a mesma e nunca parece uma cor de estado", () => {
  expect(projectColor("agent-vision")).toBe(projectColor("agent-vision"));
  const hues = Array.from({ length: 2000 }, (_, i) => projectHue(`projeto-${i}`));
  for (const hue of hues) {
    for (const state of [25, 155, 250]) expect(distance(hue, state)).toBeGreaterThanOrEqual(STATE_GAP);
  }
  // Espalhada: as três faixas permitidas recebem projetos.
  expect(new Set(hues.map((h) => (h < 130 ? "a" : h < 225 ? "b" : "c")))).toEqual(new Set(["a", "b", "c"]));
  // O texto escuro por cima (o selo do Metrô) é legível em toda cor possível.
  for (const hue of new Set(hues)) expect(contrast("oklch(0.2 0.02 265)", `oklch(0.68 0.15 ${hue})`)).toBeGreaterThanOrEqual(4.5);
});
