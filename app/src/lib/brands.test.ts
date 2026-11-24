import { expect, test } from "vitest";
import { modelBrand, providerBrand } from "./brands";

test("provedores conhecidos viram a marca certa e o resto fica neutro", () => {
  expect(providerBrand("anthropic")).toBe("anthropic");
  expect(providerBrand("openai-codex")).toBe("openai");
  expect(providerBrand("antigravity-cli")).toBe("google");
  expect(providerBrand("opencode-go")).toBe("opencode");
  expect(providerBrand("desconhecido")).toBe("other");
  expect(providerBrand(null)).toBe("other");
});

test("a marca do modelo vem do provedor, do prefixo do id ou do agent", () => {
  expect(modelBrand("omp", "x", "google-vertex")).toBe("google");
  expect(modelBrand("omp", "anthropic/claude-sonnet-5-5")).toBe("anthropic");
  expect(modelBrand("claude_code", "opus")).toBe("anthropic");
  expect(modelBrand("codex", null)).toBe("openai");
  expect(modelBrand("omp", null)).toBe("other");
});
