import { describe, expect, test } from "vitest";
import { changedOptions, effortChoices } from "./task-chat";

describe("changedOptions", () => {
  test("manda só o que mudou em relação à tarefa", () => {
    const task = { autonomy: "read_only" as const, model: null, effort: null };
    expect(changedOptions(task, {})).toEqual({});
    expect(changedOptions(task, { autonomy: "read_only", model: "", effort: "" })).toEqual({});
    expect(changedOptions(task, { autonomy: "edit", model: "opus", effort: "high" }))
      .toEqual({ autonomy: "edit", model: "opus", effort: "high" });
    // Voltar ao padrão é uma mudança quando a tarefa tinha modelo ou esforço.
    expect(changedOptions({ autonomy: "edit", model: "opus", effort: "high" }, { model: "", effort: "" }))
      .toEqual({ model: "", effort: "" });
  });
});

describe("effortChoices", () => {
  const catalog = [
    { id: "sonnet", default: true, efforts: ["low", "high"] },
    { id: "opus", default: false, efforts: ["low", "high", "max"] },
  ];

  test("segue o modelo escolhido, ou o padrão sem escolha", () => {
    expect(effortChoices(catalog, "opus", "")).toEqual(["low", "high", "max"]);
    expect(effortChoices(catalog, "", "")).toEqual(["low", "high"]);
  });

  test("id fora do catálogo aceita todos os níveis, e o esforço atual continua escolhível", () => {
    expect(effortChoices(catalog, "outro", "")).toEqual(["low", "high", "max"]);
    expect(effortChoices(catalog, "sonnet", "xhigh")).toEqual(["low", "high", "xhigh"]);
    expect(effortChoices([], "", "")).toEqual([]);
  });
});
