import { expect, test } from "vitest";
import { catalogName, resolveModel } from "./model-variants";
import { answeredAsChosen } from "./task-chat";

const catalog = [
  { id: "gemini-4-neon", name: "Gemini Neon", default: true, efforts: ["low", "high"] },
  { id: "orchestrator", name: "Orchestrator", default: false, efforts: [] },
];

test("a variante de um esforço é a família com aquele esforço", () => {
  expect(resolveModel(catalog, "gemini-4-neon")).toEqual({ model: catalog[0], effort: null });
  expect(resolveModel(catalog, "gemini-4-neon-high")).toEqual({ model: catalog[0], effort: "high" });
  expect(resolveModel(catalog, "gemini-4-neon-max")).toBeNull();
  expect(resolveModel(undefined, "gemini-4-neon")).toBeNull();
  expect(catalogName(catalog, "gemini-4-neon-high")).toBe("Gemini Neon (High)");
  expect(catalogName(catalog, "orchestrator")).toBe("Orchestrator");
});

test("a variante que respondeu é o modelo escolhido, com ou sem o catálogo", () => {
  expect(answeredAsChosen([], "gemini-4-neon", "gemini-4-neon-high")).toBe(true);
  expect(answeredAsChosen(catalog, null, "gemini-4-neon-low")).toBe(true);
  expect(answeredAsChosen(catalog, "gemini-4-neon", "gemini-helium-high")).toBe(false);
  // Aqui o `-max` é outro modelo.
  expect(answeredAsChosen([], "gpt-5.1-codex", "gpt-5.1-codex-max")).toBe(false);
});
