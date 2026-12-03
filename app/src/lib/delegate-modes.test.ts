import { expect, test } from "vitest";
import type { Preset, Project, Task } from "@/api";
import { compareSpecs, initialFields, type DelegateDefaults, type DelegateFields } from "@/lib/delegate-form";
import { deriveMode, folderConflict, modePatch, modePresets, modeUnavailable, offeredModes, projectOverridesMode, type DelegateMode } from "@/lib/delegate-modes";
import { taskDefaults } from "@/test/fixtures";

const defaults: DelegateDefaults = { agent: "claude_code", autonomy: "edit", taskTimeout: "0", defaultModels: { claude_code: "opus" }, claudeAccount: "" };
const preset = (extra: Partial<Preset>): Preset => ({
  id: "x", name: "X", description: "", agent: "claude_code", model: null, effort: null, autonomy: "edit", isolated: false,
  instructions: "", delegates_to: [], max_cost_usd: null, code_index: false, created_at: "", updated_at: "", ...extra,
});
const reviewer = preset({ id: "r", name: "Fiscal", builtin: "reviewer", autonomy: "read_only" });
const lead = preset({ id: "l", name: "Líder", builtin: "tech_lead", agent: "codex", model: "gpt", effort: "high", autonomy: "full" });
const presets = [reviewer, lead];
const roles = modePresets(presets, "");
const fields = (extra: Partial<DelegateFields> = {}): DelegateFields => ({ ...initialFields(defaults), ...extra });
const apply = (mode: DelegateMode, from = fields()) => ({ ...from, ...modePatch(mode, from, roles, presets, defaults, undefined) });
const derive = (f: DelegateFields, canIsolate = true) => {
  const own = presets.find((p) => p.name === f.role);
  return deriveMode(f, roles, { isolated: (f.presetIsolate ?? false) && canIsolate, canIsolate, preset: own });
};

test("aplicar um modo e derivar dos campos dão o mesmo modo", () => {
  for (const mode of ["direct", "review", "coordinated"] as const) expect(derive(apply(mode))).toBe(mode);
  expect(derive(apply("direct", apply("coordinated")))).toBe("direct");
});

test("o modo não traz autonomia total e sair do preset volta aos padrões", () => {
  const led = apply("coordinated");
  expect(led).toMatchObject({ role: "Líder", agent: "codex", model: "gpt", effort: "high", autonomy: "edit" });
  const back = { ...led, ...modePatch("direct", led, roles, presets, { ...defaults, autonomy: "full" }, undefined) };
  expect(back).toMatchObject({ role: "", agent: "claude_code", model: "opus", effort: null, autonomy: "edit" });
  // Fora de um preset, o que o usuário escolheu fica.
  expect(apply("review", fields({ agent: "omp", model: "m", autonomy: "read_only" }))).toMatchObject({ agent: "omp", model: "m", autonomy: "read_only" });
});

test("o que não bate com nenhum modo é personalizado", () => {
  expect(derive(fields({ role: "arquiteto" }))).toBeNull();
  expect(derive(fields({ presetIsolate: true }))).toBeNull();
  expect(derive({ ...apply("coordinated"), reviewWith: "r", presetIsolate: true })).toBeNull();
  expect(derive({ ...apply("coordinated"), alsoTo: ["omp"] })).toBeNull();
});

test("cada modo diz por que não pode", () => {
  expect(modeUnavailable("review", roles, false)).toBe("noRepo");
  expect(modeUnavailable("review", { ...roles, reviewer: undefined }, true)).toBe("noReviewer");
  expect(modeUnavailable("coordinated", { ...roles, coordinator: undefined }, true)).toBe("noCoordinator");
  expect(modeUnavailable("direct", { reviewer: undefined, coordinator: undefined }, false)).toBeNull();
});

test("item planejado oferece só o que combina, e o projeto vence o modo padrão", () => {
  expect(offeredModes({ coordinates: true })).toEqual(["coordinated"]);
  expect(offeredModes({})).toEqual(["direct", "review"]);
  expect(offeredModes({ integrates: true })).toEqual(["review"]);
  const project = (d: Project["defaults"]): Project => ({ id: "p", name: "p", path: "/p", created_at: "", defaults: d });
  expect(projectOverridesMode(project({ isolated: false }))).toBe(true);
  expect(projectOverridesMode(project({ preset_id: "l" }))).toBe(true);
  expect(projectOverridesMode(project({ agent: "codex" }))).toBe(false);
});

test("revisão na comparação vai em cada cópia", () => {
  const compared = apply("review", fields({ alsoTo: ["codex"] }));
  expect(derive(compared)).toBe("review");
  expect(compareSpecs(compared, "x", "/p", presets)).toEqual([expect.objectContaining({ agent: "codex", review_with: "r" })]);
  expect(apply("direct", compared).alsoTo).toEqual([]);
});

test("conflito só quando as duas escrevem direto na mesma pasta", () => {
  const busy = { ...taskDefaults, id: "t", agent: "codex", prompt: "", cwd: "/p/", autonomy: "edit", status: "running", isolated: false } as Task;
  const find = (task: Partial<Task>, f: Partial<DelegateFields> = {}, isolated = false) =>
    folderConflict([{ ...busy, ...task }], { cwd: "/p", fields: fields(f), isolated }, 1000);
  expect(find({})?.id).toBe("t");
  for (const task of [{ cwd: "/p2" }, { status: "completed" }, { autonomy: "read_only" }, { isolated: true },
    { status: "queued", started_at: null, start_at: "2099-01-01T00:00:00Z" }] as Partial<Task>[]) expect(find(task)).toBeNull();
  expect(find({ cwd: "/p/sub" })?.id).toBe("t");
  expect(find({}, { autonomy: "read_only" })).toBeNull();
  expect(find({}, { after: "t" })).toBeNull();
  expect(find({}, { schedule: { at: "2099-01-01T10:00", daily: false } })).toBeNull();
  expect(find({}, {}, true)).toBeNull();
});
