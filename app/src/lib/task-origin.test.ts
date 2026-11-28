import { describe, expect, it } from "vitest";
import { pluginOrigin } from "./task-origin";

describe("pluginOrigin", () => {
  it("acha o plugin pela chave <id>.by = plugin", () => {
    expect(pluginOrigin({ "workflow.etapa": "2", "workflow.by": "plugin" })).toBe("workflow");
  });
  it("ignora outros valores, chaves fora do formato e meta vazia", () => {
    expect(pluginOrigin({ "workflow.by": "user" })).toBeNull();
    expect(pluginOrigin({ "Work Flow.by": "plugin", "x.by.y": "plugin" })).toBeNull();
    expect(pluginOrigin(undefined)).toBeNull();
  });
});
