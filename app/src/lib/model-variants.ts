import type { ModelInfo } from "@/api";

type Entry = Pick<ModelInfo, "id"> & Partial<Pick<ModelInfo, "efforts">>;

/**
 * O modelo do catálogo a que um id pertence. O id pode ser a variante de um esforço (`gemini-4-neon-high`), que é como o
 * Antigravity diz qual respondeu e como tarefas e presets antigos o guardam: o catálogo tem a família (`gemini-4-neon`) e os
 * esforços dela. `effort`: o da variante; `null` quando o id é o do próprio modelo.
 */
export function resolveModel<T extends Entry>(catalog: readonly T[] | undefined, id: string): { model: T; effort: string | null } | null {
  const exact = catalog?.find((m) => m.id === id);
  if (exact) return { model: exact, effort: null };
  for (const model of catalog ?? []) {
    const effort = model.efforts?.find((e) => id === `${model.id}-${e}`);
    if (effort) return { model, effort };
  }
  return null;
}

/** O nome de um id no catálogo; numa variante, com o esforço ("Gemini Neon (High)"). */
export function catalogName(catalog: readonly (Entry & { name: string })[] | undefined, id: string): string | undefined {
  const found = resolveModel(catalog, id);
  if (!found?.effort) return found?.model.name;
  return `${found.model.name} (${found.effort[0]!.toUpperCase()}${found.effort.slice(1)})`;
}
