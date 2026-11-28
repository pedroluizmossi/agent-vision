import { describe, expect, test } from "vitest";
import { changedOptions } from "./task-chat";

describe("changedOptions", () => {
  test("manda só o que mudou em relação à tarefa", () => {
    const task = { autonomy: "read_only" as const, model: null };
    expect(changedOptions(task, {})).toEqual({});
    expect(changedOptions(task, { autonomy: "read_only", model: "" })).toEqual({});
    expect(changedOptions(task, { autonomy: "edit", model: "opus" })).toEqual({ autonomy: "edit", model: "opus" });
    // Voltar ao padrão da CLI é uma mudança quando a tarefa tinha modelo.
    expect(changedOptions({ autonomy: "edit", model: "opus" }, { model: "" })).toEqual({ model: "" });
  });
});
