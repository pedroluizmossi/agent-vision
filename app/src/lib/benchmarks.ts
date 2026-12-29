// Hooks do cache local de benchmarks e preços de modelos e casamento determinístico com os modelos
// das CLIs (espelha `crates/core/src/benchmarks.rs`). Nunca dispara chamadas externas sozinho.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type IntegrationProvider, type ModelBenchmark } from "@/api";
import { trackStartedJob, waitForJob } from "@/lib/jobs";
import { useProviders } from "@/lib/providers";

export const BENCHMARKS_KEY = ["benchmarks"] as const;

export function useBenchmarks(enabled = true) {
  return useQuery({
    queryKey: BENCHMARKS_KEY,
    queryFn: api.benchmarks,
    enabled,
    staleTime: 60_000,
    retry: false,
  });
}

/** De quem são os benchmarks guardados, para o crédito: o nome e a página que o plugin declara. */
export function useBenchmarkCredit(provider: IntegrationProvider | null | undefined): { label: string; site: string | null } | null {
  const providers = useProviders();
  if (!provider) return null;
  const found = providers.data?.find((p) => p.id === provider);
  return { label: found?.label ?? provider, site: found?.models?.site ?? null };
}

export function useSaveBenchmarkSource() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (provider: IntegrationProvider) => api.saveBenchmarkSource(provider),
    onSuccess: (data) => qc.setQueryData(BENCHMARKS_KEY, data),
  });
}

export function useBenchmarkKey() {
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: BENCHMARKS_KEY });
  const save = useMutation({
    gcTime: 0,
    mutationFn: (key: string) => api.saveBenchmarkKey(key),
    onSuccess: refresh,
  });
  const remove = useMutation({
    mutationFn: api.deleteBenchmarkKey,
    onSuccess: refresh,
  });
  return { save, remove };
}

/** Inicia a consulta (job `benchmarks.refresh`) e espera o fim; o cache novo chega pela releitura. */
export function useRefreshBenchmarks() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async () => {
      const job = await api.refreshBenchmarks();
      trackStartedJob(qc, job);
      const done = await waitForJob(qc, job.id);
      await qc.invalidateQueries({ queryKey: BENCHMARKS_KEY });
      return done;
    },
  });
}

export function useClearBenchmarkCache() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.clearBenchmarkCache,
    onSuccess: () => qc.invalidateQueries({ queryKey: BENCHMARKS_KEY }),
  });
}

function stripModelDecorations(raw: string): string {
  let s = raw.trim();
  const slash = s.lastIndexOf("/");
  if (slash >= 0) s = s.slice(slash + 1);
  const bracket = s.indexOf("[");
  if (bracket >= 0) s = s.slice(0, bracket);
  const colon = s.indexOf(":");
  if (colon >= 0) s = s.slice(0, colon);
  s = s.trim();
  const dated = s.match(/^(.*)-(\d{8}|\d{4}-\d{2}-\d{2})$/);
  return dated ? dated[1] : s;
}

function stripParens(raw: string): string {
  let out = "";
  let depth = 0;
  for (const ch of raw) {
    if (ch === "(") depth += 1;
    else if (ch === ")") depth = Math.max(0, depth - 1);
    else if (depth === 0) out += ch;
  }
  return out;
}

export function canonicalSlug(raw: string): string {
  return raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

// Só esforço e modo de raciocínio: `-max` e `-preview` nomeiam modelos distintos (`gpt-5.1-codex-max`).
const VARIANT_SUFFIXES = [
  "-non-reasoning",
  "-reasoning",
  "-thinking",
  "-adaptive",
  "-xhigh",
  "-high",
  "-medium",
  "-low",
  "-minimal",
  "-latest",
  "-default",
] as const;

function stripVariantSuffix(slug: string): string {
  let current = slug;
  while (true) {
    let stripped = false;
    for (const suffix of VARIANT_SUFFIXES) {
      if (current.endsWith(suffix) && current.length > suffix.length) {
        current = current.slice(0, -suffix.length);
        stripped = true;
        break;
      }
    }
    if (!stripped) return current;
  }
}

const CLAUDE_FAMILIES = ["opus", "sonnet", "haiku", "fable", "mythos"] as const;

function claudeSwapped(slug: string): string | null {
  if (!slug.startsWith("claude-")) return null;
  const rest = slug.slice("claude-".length);
  for (const family of CLAUDE_FAMILIES) {
    if (rest.startsWith(`${family}-`)) {
      const ver = rest.slice(family.length + 1);
      if (/^\d/.test(ver)) return `claude-${ver}-${family}`;
    }
    if (rest.endsWith(`-${family}`)) {
      const ver = rest.slice(0, -(family.length + 1));
      if (/^\d/.test(ver)) return `claude-${family}-${ver}`;
    }
  }
  return null;
}

function candidateKeys(modelId: string, modelName?: string | null): string[] {
  const keys: string[] = [];
  const push = (key: string) => {
    if (key && !keys.includes(key)) keys.push(key);
  };
  const pushWithClaude = (slug: string) => {
    push(slug);
    const swapped = claudeSwapped(slug);
    if (swapped) push(swapped);
    if (CLAUDE_FAMILIES.some((family) => slug.startsWith(`${family}-`))) {
      const full = `claude-${slug}`;
      push(full);
      const fullSwapped = claudeSwapped(full);
      if (fullSwapped) push(fullSwapped);
    }
  };

  pushWithClaude(canonicalSlug(stripModelDecorations(modelId)));
  if (modelName) {
    pushWithClaude(canonicalSlug(stripModelDecorations(stripParens(modelName))));
  }
  return keys;
}

/** Entre candidatos ao mesmo modelo, o de maior índice de inteligência (a variante de mais esforço). */
function compareBenchmarks(a: ModelBenchmark, b: ModelBenchmark): number {
  const aHas = a.intelligence_index != null ? 1 : 0;
  const bHas = b.intelligence_index != null ? 1 : 0;
  if (bHas !== aHas) return bHas - aHas;
  const aIntel = a.intelligence_index ?? -1;
  const bIntel = b.intelligence_index ?? -1;
  if (bIntel !== aIntel) return bIntel - aIntel;
  if (a.slug.length !== b.slug.length) return a.slug.length - b.slug.length;
  return a.slug.localeCompare(b.slug) || a.name.localeCompare(b.name);
}

type BenchmarkIndex = {
  /** Slug normalizado. */
  exact: Map<string, ModelBenchmark>;
  /** Slug sem o sufixo de esforço ou raciocínio. */
  base: Map<string, ModelBenchmark>;
  /** Nome de exibição sem parênteses. */
  name: Map<string, ModelBenchmark>;
};

// As chaves normalizadas de cada lista do cache, montadas uma vez: o seletor e a tabela de uso
// perguntam por todos os modelos a cada render.
const indexes = new WeakMap<readonly ModelBenchmark[], BenchmarkIndex>();

function indexOf(models: readonly ModelBenchmark[]): BenchmarkIndex {
  let index = indexes.get(models);
  if (index) return index;
  index = { exact: new Map(), base: new Map(), name: new Map() };
  const put = (map: Map<string, ModelBenchmark>, key: string, model: ModelBenchmark) => {
    if (!key) return;
    const best = map.get(key);
    if (!best || compareBenchmarks(model, best) < 0) map.set(key, model);
  };
  for (const model of models) {
    const slug = canonicalSlug(model.slug);
    put(index.exact, slug, model);
    put(index.base, stripVariantSuffix(slug), model);
    put(index.name, canonicalSlug(stripParens(model.name)), model);
  }
  indexes.set(models, index);
  return index;
}

/**
 * Encontra o benchmark correspondente a um modelo da CLI (`id` e `name` opcionais).
 * Mantém a mesma regra estrita de `crates/core/src/benchmarks.rs` para evitar falsos positivos entre
 * versões: slug exato, slug sem sufixo de esforço e nome sem parênteses, com o id antes do nome.
 */
export function matchModelBenchmark(
  models: readonly ModelBenchmark[] | undefined,
  modelId: string,
  modelName?: string | null,
): ModelBenchmark | undefined {
  if (!models || models.length === 0) return undefined;
  const keys = candidateKeys(modelId, modelName);
  const index = indexOf(models);
  for (const key of keys) {
    const found = index.exact.get(key);
    if (found) return found;
  }
  for (const key of keys) {
    const found = index.base.get(stripVariantSuffix(key));
    if (found) return found;
  }
  for (const key of keys) {
    const found = index.name.get(key);
    if (found) return found;
  }
  return undefined;
}

/** Diferença de índice até a qual dois modelos contam como parecidos. */
const SIMILAR_POINTS = 2;
/** Fração do custo de rodar o índice a partir da qual a alternativa vale a sugestão. */
const CHEAPER_RATIO = 0.7;

export type CheaperAlternative<T> = {
  /** O candidato de quem a lista veio. */
  item: T;
  benchmark: ModelBenchmark;
  /** Quanto custa a menos para rodar o índice de inteligência, de 0 a 1. */
  saving: number;
};

/**
 * Entre os candidatos, o mais barato de rodar no índice de inteligência que
 * ainda fica a até dois pontos do alvo. O custo de rodar o índice já conta quantos tokens o modelo
 * gasta, o que o preço por token não mostra.
 */
export function cheaperAlternative<T>(
  target: ModelBenchmark | undefined,
  candidates: readonly { item: T; benchmark: ModelBenchmark | undefined }[],
): CheaperAlternative<T> | undefined {
  if (target?.intelligence_index == null || target.index_cost_usd == null) return undefined;
  let best: CheaperAlternative<T> | undefined;
  for (const { item, benchmark } of candidates) {
    if (!benchmark || benchmark === target) continue;
    if (benchmark.intelligence_index == null || benchmark.index_cost_usd == null) continue;
    if (benchmark.intelligence_index < target.intelligence_index - SIMILAR_POINTS) continue;
    if (benchmark.index_cost_usd > target.index_cost_usd * CHEAPER_RATIO) continue;
    const saving = 1 - benchmark.index_cost_usd / target.index_cost_usd;
    if (!best || saving > best.saving) best = { item, benchmark, saving };
  }
  return best;
}
