import { describe, expect, it } from "vitest";
import type { ModelBenchmark } from "@/api";
import { cheaperAlternative, matchModelBenchmark } from "@/lib/benchmarks";

const SAMPLE: ModelBenchmark[] = [
  {
    slug: "claude-opus-5-5",
    name: "Claude Opus 5.5",
    creator: "Anthropic",
    intelligence_index: 61,
    engineering_index: 58.2,
    index_cost_usd: 3000,
    tokens_per_second: 92,
    ttft_seconds: 1.1,
    price: { input: 4, output: 20, cached: 0.4, cache_write: null },
  },
  { slug: "claude-opus-4-8", name: "Claude Opus 4.8", creator: "Anthropic", intelligence_index: 57 },
  { slug: "claude-haiku-4-5", name: "Claude Haiku 4.5", creator: "Anthropic", intelligence_index: 42 },
  { slug: "gpt-6-2-sol-high", name: "GPT-6.2-Sol (high)", creator: "OpenAI", intelligence_index: 63.1 },
  { slug: "gpt-6-2-sol-low", name: "GPT-6.2-Sol (low)", creator: "OpenAI", intelligence_index: 55 },
  { slug: "gpt-5-1-codex", name: "GPT-5.1 Codex", creator: "OpenAI", intelligence_index: 50 },
  // O esforço no nome com o mesmo slug: fica a linha de maior índice.
  { id: "a", slug: "glm-5-3", name: "GLM-5.3", intelligence_index: 28 },
  { id: "b", slug: "glm-5-3", name: "GLM-5.3 (Max)", intelligence_index: 31.7 },
];

describe("matchModelBenchmark", () => {
  it("casa prefixo de provedor, sufixo de contexto longo e data", () => {
    expect(matchModelBenchmark(SAMPLE, "anthropic/claude-opus-5-5[1m]")?.slug).toBe("claude-opus-5-5");
    expect(matchModelBenchmark(SAMPLE, "claude-haiku-4-5-20251001")?.slug).toBe("claude-haiku-4-5");
    expect(matchModelBenchmark(SAMPLE, "claude-haiku-4-5-2025-10-01")?.slug).toBe("claude-haiku-4-5");
  });

  it("casa alias do Claude Code pelo nome de exibição", () => {
    expect(matchModelBenchmark(SAMPLE, "opus", "Opus 5.5")?.slug).toBe("claude-opus-5-5");
  });

  it("casa ordem invertida de versão e família do Claude", () => {
    expect(matchModelBenchmark(SAMPLE, "claude-4-5-haiku")?.slug).toBe("claude-haiku-4-5");
    expect(
      matchModelBenchmark([{ slug: "claude-5-5-sonnet-thinking", name: "Claude 5.5 Sonnet" }], "claude-sonnet-5-5")?.slug,
    ).toBe("claude-5-5-sonnet-thinking");
  });

  it("casa modelos do Codex com ponto na versão e prefere o maior índice entre variantes", () => {
    expect(matchModelBenchmark(SAMPLE, "openai-codex/gpt-6.2-sol")?.slug).toBe("gpt-6-2-sol-high");
    expect(matchModelBenchmark(SAMPLE, "glm-5.3")?.name).toBe("GLM-5.3 (Max)");
  });

  it("não confunde versões diferentes do mesmo modelo", () => {
    expect(matchModelBenchmark(SAMPLE, "claude-opus-4")).toBeUndefined();
    expect(matchModelBenchmark(SAMPLE, "modelo-desconhecido")).toBeUndefined();
  });

  it("trata -max e -preview como modelos distintos", () => {
    expect(matchModelBenchmark(SAMPLE, "gpt-5.1-codex")?.slug).toBe("gpt-5-1-codex");
    expect(matchModelBenchmark(SAMPLE, "gpt-5.1-codex-max")).toBeUndefined();
    expect(matchModelBenchmark([{ slug: "gpt-5-1-codex-max", name: "GPT-5.1 Codex Max" }], "gpt-5.1-codex")).toBeUndefined();
  });
});

describe("cheaperAlternative", () => {
  const target: ModelBenchmark = { slug: "caro", name: "Caro", intelligence_index: 60, index_cost_usd: 3000 };
  const candidate = (slug: string, intelligence_index: number, index_cost_usd?: number) => ({
    item: slug,
    benchmark: { slug, name: slug, intelligence_index, index_cost_usd } satisfies ModelBenchmark,
  });

  it("sugere o mais barato de rodar entre os de índice parecido", () => {
    const found = cheaperAlternative(target, [
      candidate("fraco", 50, 100),
      candidate("parecido", 58.5, 1500),
      candidate("melhor-e-barato", 61, 900),
      candidate("quase-o-mesmo-preco", 60, 2800),
      candidate("sem-custo", 62),
    ]);
    expect(found?.item).toBe("melhor-e-barato");
    expect(found?.saving).toBeCloseTo(0.7);
  });

  it("não sugere nada sem índice ou custo do alvo, nem quando ninguém compensa", () => {
    expect(cheaperAlternative({ slug: "x", name: "x", intelligence_index: 60 }, [candidate("b", 60, 10)])).toBeUndefined();
    expect(cheaperAlternative(target, [candidate("fraco", 50, 100), candidate("caro2", 60, 2500)])).toBeUndefined();
    expect(cheaperAlternative(target, [{ item: "ele", benchmark: target }])).toBeUndefined();
  });
});
