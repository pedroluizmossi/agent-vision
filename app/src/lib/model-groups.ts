import type { ModelInfo } from "@/api";

/** Agrupa por provedor, na ordem em que a CLI listou; sem provedor vira um grupo só, sem título. */
export function groupByProvider(models: ModelInfo[]) {
  const groups = new Map<string | null, ModelInfo[]>();
  for (const m of models) {
    const list = groups.get(m.provider) ?? [];
    list.push(m);
    groups.set(m.provider, list);
  }
  return [...groups].map(([provider, list]) => ({ provider, models: list }));
}

/** O id curto dos modelos de mesmo nome num provider ("claude-haiku-4-5-20251001"), para diferenciá-los. */
export function modelDetail(siblings: ReadonlyArray<Pick<ModelInfo, "id" | "name">>, model: Pick<ModelInfo, "id" | "name">): string | null {
  const repeated = siblings.filter((m) => m.name === model.name).length > 1;
  return repeated ? model.id.slice(model.id.lastIndexOf("/") + 1) : null;
}
