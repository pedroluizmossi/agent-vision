import { describe, expect, it } from "vitest";
import type { ModelInfo } from "@/api";
import { visibleModels } from "./model-visibility";

const model = (id: string, blocked = false): ModelInfo => ({
  id, name: id, description: null, provider: null, default: false, efforts: [], default_effort: null, ...(blocked ? { blocked } : {}),
});

describe("modelos à vista", () => {
  it("tira os bloqueados, menos o já escolhido", () => {
    const catalog = [model("a"), model("b", true), model("c", true)];
    expect(visibleModels(catalog).map((m) => m.id)).toEqual(["a"]);
    expect(visibleModels(catalog, "c").map((m) => m.id)).toEqual(["a", "c"]);
  });
});
