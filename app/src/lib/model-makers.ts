import type { AgentKind } from "@/api";

/**
 * A empresa que faz um modelo, tirada do nome dele: no Oh My Pi um provedor como o `opencode-go` revende modelos de várias.
 * O nome é o do arquivo em `assets/makers/`. A ordem decide os nomes que citam duas empresas (`deepseek-r1-distill-llama`).
 */
const MAKERS: [RegExp, string][] = [
  [/claude|anthropic/, "anthropic"],
  [/deepseek/, "deepseek"],
  [/nemotron|nvidia/, "nvidia"],
  [/gpt|openai|codex|^o\d/, "openai"],
  [/gemini|gemma|google|antigravity/, "google"],
  [/grok|^x-?ai$/, "xai"],
  [/^glm|^z-?ai|zhipu/, "zai"],
  [/kimi|moonshot/, "moonshot"],
  [/minimax/, "minimax"],
  [/^mimo|xiaomi/, "xiaomi"],
  [/qwen|qwq|alibaba/, "qwen"],
  [/^hy\d|hunyuan|tencent/, "tencent"],
  [/^step-?\d|stepfun/, "stepfun"],
  [/longcat|meituan/, "meituan"],
  [/^muse-|llama|^meta/, "meta"],
  [/mistral|codestral|devstral|magistral/, "mistral"],
];

/** Serviços que só revendem: dão ícone ao provedor, nunca ao modelo. */
const HOSTS: [RegExp, string][] = [
  [/opencode/, "opencode"],
  [/openrouter/, "openrouter"],
  [/groq/, "groq"],
  [/cerebras/, "cerebras"],
  [/github|copilot/, "github"],
];

const AGENT_MAKER: Partial<Record<AgentKind, string>> = { claude_code: "anthropic", codex: "openai", agy: "google" };

const match = (list: [RegExp, string][], name: string) => list.find(([pattern]) => pattern.test(name))?.[1] ?? null;

/** A empresa do modelo: pelo nome (o fim do id), por quem o publica (`openrouter/meta/...`) ou pela CLI. `null`: desconhecida. */
export function modelMaker(agent: AgentKind, id: string | null | undefined): string | null {
  const parts = (id ?? "").toLowerCase().split("/").reverse();
  for (const part of parts) {
    const maker = match(MAKERS, part);
    if (maker) return maker;
  }
  return AGENT_MAKER[agent] ?? null;
}

/** O ícone de um provedor do Oh My Pi: o serviço ou a própria empresa. */
export const providerMaker = (provider: string) => match(HOSTS, provider.toLowerCase()) ?? match(MAKERS, provider.toLowerCase());

const FILES = import.meta.glob<string>("../assets/makers/*.svg", { eager: true, query: "?url", import: "default" });

/** O endereço do ícone da empresa. */
export const makerIcon = (maker: string | null) => (maker ? FILES[`../assets/makers/${maker}.svg`] : undefined);
