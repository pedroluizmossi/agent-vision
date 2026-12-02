import type { AgentKind, BuiltinProvider } from "@/api";

/**
 * Marcas de IA com cor própria. A cor de cada uma fica em `--brand-<marca>` (`index.css`) e é
 * aplicada com `data-brand` + as classes `text-brand`, `bg-brand`, `border-brand`.
 */
export const BRANDS = [
  "anthropic",
  "openai",
  "google",
  "xai",
  "mistral",
  "deepseek",
  "meta",
  "openrouter",
  "groq",
  "cerebras",
  "github",
  "amazon",
  "azure",
  "opencode",
  "omp",
  "other",
] as const;

export type Brand = (typeof BRANDS)[number];

/** Cor das integrações embutidas (GitHub, Azure DevOps); outra fonte usa `other` (`lib/work-item-sources.ts`). */
export const INTEGRATION_BRAND: Record<BuiltinProvider, Brand> = {
  github: "github",
  azure_devops: "azure",
};

export const AGENT_BRAND: Record<AgentKind, Brand> = {
  claude_code: "anthropic",
  codex: "openai",
  omp: "omp",
};

const PROVIDER_PATTERNS: [RegExp, Brand][] = [
  [/anthropic|claude/, "anthropic"],
  [/openai|codex|gpt|azure/, "openai"],
  [/google|gemini|vertex|antigravity/, "google"],
  [/xai|grok/, "xai"],
  [/mistral|codestral/, "mistral"],
  [/deepseek/, "deepseek"],
  [/meta|llama/, "meta"],
  [/openrouter/, "openrouter"],
  [/groq/, "groq"],
  [/cerebras/, "cerebras"],
  [/github|copilot/, "github"],
  [/amazon|bedrock|aws/, "amazon"],
  [/opencode/, "opencode"],
];

/**
 * Variação de luminosidade dos itens de uma mesma marca, na ordem em que aparecem: o primeiro na cor da marca, os
 * outros mais claros e mais escuros. Com cinco modelos Claude, todos ficam laranja e ainda se distinguem.
 */
const BRAND_SHADES = [0, 0.12, -0.12, 0.22, -0.2];

/** Cor CSS da marca no tom `n` (`BRAND_SHADES`): o 0 é a própria `--brand-<marca>`. */
export function brandColor(brand: Brand, n = 0): string {
  const shade = BRAND_SHADES[n % BRAND_SHADES.length]!;
  return shade === 0 ? `var(--brand-${brand})` : `oklch(from var(--brand-${brand}) clamp(0.3, calc(l + ${shade}), 0.95) c h)`;
}

/** Marca de um provedor (`anthropic`, `openai-codex`, `google-vertex`...). */
export function providerBrand(provider: string | null | undefined): Brand {
  const name = provider?.toLowerCase() ?? "";
  return PROVIDER_PATTERNS.find(([pattern]) => pattern.test(name))?.[1] ?? "other";
}

/**
 * Marca do modelo de uma tarefa ou sugestão: o provedor informado, o prefixo `provedor/` do id
 * (Oh My Pi) ou, sem isso, a marca do próprio agent.
 */
export function modelBrand(agent: AgentKind, model: string | null | undefined, provider?: string | null): Brand {
  if (provider) return providerBrand(provider);
  const prefix = model?.includes("/") ? model.split("/")[0] : null;
  if (prefix) return providerBrand(prefix);
  return agent === "omp" ? "other" : AGENT_BRAND[agent];
}
