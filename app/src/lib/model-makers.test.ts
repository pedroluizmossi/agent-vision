import { expect, test } from "vitest";
import { makerIcon, modelMaker, providerMaker } from "./model-makers";

test("a empresa sai do nome do modelo, mesmo com todos no mesmo provedor", () => {
  const makers = {
    "deepseek-v4.1-flash": "deepseek", "claude-haiku-5-5": "anthropic", "gemini-4-argon": "google", "gpt-6-luna": "openai", "grok-4.7": "xai",
    "glm-5.4": "zai", "kimi-k3": "moonshot", "minimax-m4": "minimax", "mimo-v2.6-pro": "xiaomi", "qwen4-max": "qwen", hy4: "tencent",
    "step-5": "stepfun", "longcat-2.5": "meituan", "muse-ember-1.1": "meta",
  };
  for (const [id, maker] of Object.entries(makers)) {
    expect(modelMaker("omp", `opencode-go/${id}`), id).toBe(maker);
    expect(makerIcon(maker), maker).toBeTruthy();
  }
  expect(modelMaker("omp", "opencode-go/iceman-contributor-free"), "sem palpite").toBeNull();
});

test("quem publica e a CLI decidem quando o nome não diz", () => {
  expect(modelMaker("omp", "openrouter/meta/novo")).toBe("meta");
  expect(modelMaker("omp", "groq/deepseek-r1-distill-llama-70b")).toBe("deepseek");
  expect(modelMaker("claude_code", "opus")).toBe("anthropic");
  expect(modelMaker("agy", "claude-opus-5-5")).toBe("anthropic");
  expect(modelMaker("omp", null)).toBeNull();
});

test("o provedor mostra o serviço ou a empresa", () => {
  expect(providerMaker("opencode-go")).toBe("opencode");
  expect(providerMaker("openai-codex")).toBe("openai");
  expect(providerMaker("desconhecido")).toBeNull();
  for (const host of ["opencode", "openrouter", "groq", "cerebras", "github"]) expect(makerIcon(host), host).toBeTruthy();
});
