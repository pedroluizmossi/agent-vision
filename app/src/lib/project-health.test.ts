import { expect, test } from "vitest";
import type { HealthGroup } from "@/api";
import { change, sortGroups, validPeriod } from "@/lib/project-health";

test("variação só quando o período anterior tem base", () => {
  expect(change(15, 10)).toBeCloseTo(0.5);
  expect(change(5, 10)).toBeCloseTo(-0.5);
  expect(change(5, 0)).toBeNull();
  expect(change(null, 3)).toBeNull();
});

test("período salvo inválido volta ao padrão", () => {
  expect(validPeriod(7)).toBe(7);
  expect(validPeriod(12)).toBe(30);
  expect(validPeriod("x")).toBe(30);
});

test("ordena os grupos com vazios no fim", () => {
  const group = (agent: HealthGroup["agent"], cost: number, success: number | null): HealthGroup =>
    ({ agent, model: null, tasks: 1, success, cost, median_duration: null });
  const groups = [group("claude_code", 5, 0.5), group("codex", 1, 1), group("omp", 2, null)];
  const label = (g: HealthGroup) => g.agent;
  const order = (key: "cost" | "success" | "group", dir: "asc" | "desc") => sortGroups(groups, { key, dir }, label).map((g) => g.agent);
  expect(order("cost", "desc")).toEqual(["claude_code", "omp", "codex"]);
  expect(order("success", "asc")).toEqual(["claude_code", "codex", "omp"]);
  expect(order("success", "desc")).toEqual(["codex", "claude_code", "omp"]);
  expect(order("group", "asc")).toEqual(["claude_code", "codex", "omp"]);
});
