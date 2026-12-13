import { describe, expect, it } from "vitest";
import { DEFAULT_HOME_LAYOUT, keepAbsentPlugins, readHomeLayout } from "./layout";

describe("layout da visão geral", () => {
  it("salvar sem o plugin na tela guarda o bloco dele como estava", () => {
    const stored = { zones: { ...DEFAULT_HOME_LAYOUT.zones, side: ["plugin.todo/agenda", ...DEFAULT_HOME_LAYOUT.zones.side] }, hidden: ["plugin.x/y"] };
    // Plugin desligado: o layout lido não tem os blocos dele.
    const read = readHomeLayout(stored, []);
    expect(read.zones.side).not.toContain("plugin.todo/agenda");
    const saved = keepAbsentPlugins(stored, read, []);
    expect(saved.zones.side).toContain("plugin.todo/agenda");
    expect(saved.hidden).toEqual(["plugin.x/y"]);
    // Com o plugin na tela, o que o usuário salvou vale (não duplica).
    const shown = readHomeLayout(stored, ["plugin.todo/agenda"]);
    const again = keepAbsentPlugins(stored, shown, ["plugin.todo/agenda"]);
    expect(again.zones.side.filter((b) => b === "plugin.todo/agenda")).toHaveLength(1);
  });
});
