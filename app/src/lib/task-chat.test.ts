import { describe, expect, test } from "vitest";
import { answeredAsChosen, changedOptions, effortChoices } from "./task-chat";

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

test("o modelo que respondeu casa com o escolhido mesmo por apelido", () => {
  const catalog = [
    { id: "opus", name: "Opus 5.5", default: true },
    { id: "haiku", name: "Haiku 5.5", default: false },
    { id: "claude-opus-5", name: "Opus 5", default: false },
  ];
  expect(answeredAsChosen(catalog, "opus", "claude-opus-5-5[1m]")).toBe(true);
  expect(answeredAsChosen(catalog, null, "claude-opus-5-5")).toBe(true);
  expect(answeredAsChosen(catalog, "haiku", "claude-haiku-5-5-20260101")).toBe(true);
  expect(answeredAsChosen(catalog, "haiku", "claude-sonnet-5-5")).toBe(false);
  expect(answeredAsChosen(catalog, "opus", "claude-opus-5")).toBe(false);
  expect(answeredAsChosen(catalog, "claude-opus-5", "claude-opus-5-5")).toBe(false);
  // Sem catálogo.
  expect(answeredAsChosen([], "sonnet", "claude-sonnet-5-5")).toBe(true);
  expect(answeredAsChosen([], "gpt-6.2-sol", "gpt-6.2-sol-mini")).toBe(false);
  expect(answeredAsChosen([], "openai/gpt-6.2-sol", "gpt-6.2-sol")).toBe(true);
  expect(answeredAsChosen([], null, "claude-opus-5-5")).toBe(false);
});
