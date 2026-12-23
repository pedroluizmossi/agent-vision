import { expect, test } from "vitest";
import type { Preset, Project, Task, TaskTemplate } from "@/api";
import {
  SUBMITTED_PATCH,
  buildSpec,
  compareSpecs,
  defaultProject,
  defaultScheduleTime,
  delegateReducer,
  initialFields,
  isScheduleInvalid,
  isTask,
  openFields,
  parseCriteria,
  projectDefaultsPatch,
  switchProjectPatch,
  taskPatch,
  templateInput,
  templatePatch,
  waitableTasks,
  type DelegateDefaults,
  type DelegateFields,
  type SpecContext,
} from "@/lib/delegate-form";
import { taskDefaults } from "@/test/fixtures";

const DEFAULTS: DelegateDefaults = {
  agent: "claude_code",
  autonomy: "full",
  taskTimeout: "30",
  defaultModels: { codex: "gpt-5" },
  claudeAccount: "",
};

function preset(extra: Partial<Preset> = {}): Preset {
  return {
    id: "p1",
    name: "Revisor",
    description: "",
    agent: "codex",
    model: "gpt-5-mini",
    effort: "high",
    autonomy: "read_only",
    isolated: true,
    instructions: "",
    delegates_to: [],
    code_index: false,
    created_at: "2026-11-24T00:00:00Z",
    updated_at: "2026-11-24T00:00:00Z",
    ...extra,
  };
}

function project(extra: Partial<Project> = {}): Project {
  return { id: "proj", name: "Projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z", ...extra };
}

function task(extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id: "t1",
    agent: "claude_code",
    prompt: "Corrigir o login",
    cwd: "/home/dev/projeto",
    role: null,
    model: null,
    autonomy: "full",
    status: "running",
    created_at: "2026-11-24T11:00:00Z",
    started_at: "2026-11-24T11:00:00Z",
    finished_at: null,
    exit_code: null,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const fields = (extra: Partial<DelegateFields> = {}): DelegateFields => ({ ...initialFields(DEFAULTS), ...extra });

const ctx = (extra: Partial<SpecContext> = {}): SpecContext => ({
  prompt: "Corrigir o login",
  cwd: "/home/dev/projeto",
  preset: undefined,
  presets: [],
  isolated: false,
  waitable: [],
  ...extra,
});

test("abrir volta aos padrões, com o modelo padrão do agent, e não tem a conta", () => {
  expect(initialFields(DEFAULTS).timeout).toBe(30);
  expect(initialFields(DEFAULTS).account).toBeNull();
  expect(initialFields({ ...DEFAULTS, claudeAccount: "claude-work" }).account).toBe("claude-work");
  const open = openFields({ ...DEFAULTS, agent: "codex" }, "proj");
  expect(open).toMatchObject({ agent: "codex", projectId: "proj", model: "gpt-5", role: "", alsoTo: [], criteria: "" });
  expect("account" in open).toBe(false);
});

test("escolher um preset preenche agent, modelo, esforço, autonomia e worktree", () => {
  const presets = [preset()];
  const next = delegateReducer(fields(), { type: "role", value: " revisor ", presets });
  expect(next).toMatchObject({ role: " revisor ", agent: "codex", model: "gpt-5-mini", effort: "high", autonomy: "read_only", presetIsolate: true });
  // Continuar digitando o mesmo preset não desfaz ajustes.
  const adjusted = { ...next, autonomy: "full" as const };
  expect(delegateReducer(adjusted, { type: "role", value: "Revisor", presets }).autonomy).toBe("full");
  // Uma função livre tira a worktree do preset.
  expect(delegateReducer(next, { type: "role", value: "outra", presets }).presetIsolate).toBeNull();
});

test("trocar o agent usa o modelo padrão dele e limpa o esforço", () => {
  const state = fields({ model: "x", effort: "high" });
  expect(delegateReducer(state, { type: "agent", agent: "codex", defaultModels: DEFAULTS.defaultModels })).toMatchObject({ agent: "codex", model: "gpt-5", effort: null });
  expect(delegateReducer(state, { type: "agent", agent: "claude_code", defaultModels: {} })).toBe(state);
});

test("marcar e desmarcar agents para comparar", () => {
  const on = delegateReducer(fields(), { type: "compare", agent: "codex", on: true });
  expect(on.alsoTo).toEqual(["codex"]);
  expect(delegateReducer(on, { type: "compare", agent: "codex", on: false }).alsoTo).toEqual([]);
});

test("padrões do projeto: preset, agent, autonomia e worktree", () => {
  const presets = [preset({ autonomy: "full" })];
  expect(projectDefaultsPatch(project(), presets, {})).toEqual({});
  expect(projectDefaultsPatch(project({ defaults: { preset_id: "p1" } }), presets, {})).toMatchObject({
    role: "Revisor", agent: "codex", autonomy: "full", presetIsolate: true,
  });
  expect(projectDefaultsPatch(project({ defaults: { agent: "codex", autonomy: "full", isolated: false } }), [], DEFAULTS.defaultModels)).toEqual({
    agent: "codex", model: "gpt-5", autonomy: "full", presetIsolate: false,
  });
  // Com preset, o agent do projeto vale, e o modelo e o esforço do preset não vão para outra CLI.
  expect(projectDefaultsPatch(project({ defaults: { preset_id: "p1", agent: "omp" } }), presets, DEFAULTS.defaultModels)).toMatchObject({
    agent: "omp", model: null, effort: null,
  });
});

test("trocar para um projeto sem padrões remove o preset herdado e preserva ajustes manuais", () => {
  const from = project({ defaults: { preset_id: "p1" } });
  const presets = [preset()];
  const fields = { ...initialFields(DEFAULTS), ...projectDefaultsPatch(from, presets, DEFAULTS.defaultModels) };
  const patch = switchProjectPatch(fields, from, project(), presets, DEFAULTS);
  expect({ ...fields, ...patch }).toMatchObject({
    role: "", agent: "claude_code", model: null, effort: null, autonomy: "full", presetIsolate: null,
  });
  const custom = delegateReducer(fields, { type: "role", value: "Texto livre", presets });
  expect({ ...custom, ...switchProjectPatch(custom, from, project(), presets, DEFAULTS) })
    .toMatchObject({ role: "Texto livre", agent: "claude_code", autonomy: "full", model: null, effort: null });
  const edited = { ...fields, autonomy: "full" as const, presetIsolate: false };
  expect({ ...edited, ...switchProjectPatch(edited, from, project(), presets, DEFAULTS) })
    .toMatchObject({ role: "", autonomy: "full", presetIsolate: false });
});

test("modelo: usa o nome do preset e só troca o projeto se ele existe", () => {
  const template: TaskTemplate = {
    id: "tpl", created_at: "", updated_at: "", name: "Testes", agent: "codex", prompt: "rode", project_id: "sumiu",
    preset_id: "p1", role: "x", model: null, effort: null, autonomy: "full", isolated: false,
  };
  const patch = templatePatch(template, [preset()], [project()]);
  expect(patch).toMatchObject({ role: "Revisor", autonomy: "full", presetIsolate: false });
  expect("projectId" in patch).toBe(false);
  expect(templatePatch({ ...template, project_id: "proj" }, [], [project()])).toMatchObject({ role: "x", projectId: "proj" });
});

test("editar e reenviar copia a tarefa e acha o projeto pela pasta", () => {
  const patch = taskPatch(task({ cwd: "/home/dev/projeto/sub", account: "claude-work", autonomy: "full" }), [], [project()]);
  expect(patch).toMatchObject({ projectId: "proj", account: "claude-work", autonomy: "full", presetIsolate: false, role: "" });
  expect(isTask(task())).toBe(true);
  expect(isTask({ prompt: "x" })).toBe(false);
});

test("agenda: próxima hora cheia e horário inválido ou no passado", () => {
  const now = new Date(2026, 10, 24, 10, 25).getTime();
  expect(defaultScheduleTime(now)).toBe("2026-11-24T11:00");
  expect(isScheduleInvalid(null, now)).toBe(false);
  expect(isScheduleInvalid({ at: "", daily: false }, now)).toBe(true);
  expect(isScheduleInvalid({ at: "2026-11-24T09:00", daily: false }, now)).toBe(true);
  expect(isScheduleInvalid({ at: "2026-11-24T11:00", daily: true }, now)).toBe(false);
});

test("critérios: um por linha, sem linhas vazias", () => {
  expect(parseCriteria(" passa no CI \n\n  sem warnings ")).toEqual(["passa no CI", "sem warnings"]);
});

test("projeto inicial: o da tarefa aberta, o último usado ou o primeiro", () => {
  const projects = [project(), project({ id: "outro", path: "/home/dev/outro" })];
  expect(defaultProject(projects, "/home/dev/outro/src", "proj")).toBe("outro");
  expect(defaultProject(projects, null, "outro")).toBe("outro");
  expect(defaultProject(projects, null, "sumiu")).toBe("proj");
  expect(defaultProject([], null, null)).toBeNull();
});

test("só tarefas principais ativas do projeto podem ser esperadas", () => {
  const tasks = [
    task({ id: "a" }),
    task({ id: "b", status: "completed" }),
    task({ id: "c", parent_id: "a" }),
    task({ id: "d", cwd: "/home/dev/outro" }),
  ];
  expect(waitableTasks(tasks, project(), [project()]).map((t) => t.id)).toEqual(["a"]);
  expect(waitableTasks(tasks, undefined, [project()])).toEqual([]);
});

test("o pedido só leva os campos opcionais quando valem", () => {
  expect(buildSpec(fields({ role: " revisor " }), ctx())).toEqual({
    agent: "claude_code",
    prompt: "Corrigir o login",
    cwd: "/home/dev/projeto",
    role: "revisor",
    preset_id: null,
    model: null,
    effort: null,
    autonomy: "full",
    isolated: false,
    source: null,
    timeout_secs: 1800,
  });
});

test("o pedido com preset, espera, agenda, critérios, revisão e conta", () => {
  const p = preset();
  const spec = buildSpec(
    fields({
      role: "Revisor",
      model: " gpt-5 ",
      after: "a",
      schedule: { at: "2026-11-24T11:00", daily: true },
      autoRetry: 2,
      timeout: 0,
      criteria: "passa no CI",
      reviewWith: "p1",
      account: "claude-work",
    }),
    ctx({ preset: p, presets: [p], isolated: true, waitable: [task({ id: "a" })] }),
  );
  expect(spec).toMatchObject({
    role: null,
    preset_id: "p1",
    model: "gpt-5",
    after: "a",
    start_at: new Date("2026-11-24T11:00").toISOString(),
    repeat_daily: true,
    auto_retry: 2,
    criteria: ["passa no CI"],
    review_with: "p1",
    account: "claude-work",
  });
  expect(spec).not.toHaveProperty("timeout_secs");
  // Espera por tarefa que já não está ativa, revisão sem worktree e conta de outro agent não vão.
  const other = buildSpec(fields({ agent: "codex", after: "x", reviewWith: "p1", account: "claude-work" }), ctx({ presets: [p] }));
  expect(other).not.toHaveProperty("after");
  expect(other).not.toHaveProperty("review_with");
  expect(other).not.toHaveProperty("account");
});

test("comparar manda o mesmo pedido aos outros agents, sempre na worktree", () => {
  const specs = compareSpecs(fields({ alsoTo: ["claude_code", "codex", "omp"], role: " x ", model: "m" }), "rode", "/p");
  expect(specs).toEqual([
    { agent: "codex", prompt: "rode", cwd: "/p", role: "x", autonomy: "full", isolated: true, source: null, timeout_secs: 1800 },
    { agent: "omp", prompt: "rode", cwd: "/p", role: "x", autonomy: "full", isolated: true, source: null, timeout_secs: 1800 },
  ]);
});

test("salvar como modelo", () => {
  expect(templateInput(" Testes ", fields({ role: "Revisor" }), { prompt: "rode", projectId: "proj", preset: preset(), isolated: true })).toEqual({
    name: "Testes",
    agent: "claude_code",
    prompt: "rode",
    project_id: "proj",
    preset_id: "p1",
    role: null,
    model: null,
    effort: null,
    autonomy: "full",
    isolated: true,
  });
});

test("depois de enviar, a conta, a autonomia e os limites ficam", () => {
  expect(Object.keys(SUBMITTED_PATCH)).not.toContain("account");
  expect(Object.keys(SUBMITTED_PATCH)).not.toContain("autonomy");
  expect(Object.keys(SUBMITTED_PATCH)).not.toContain("timeout");
});

test("comparar leva a hora, a espera, o tempo, o reenvio e os critérios aos outros agents", () => {
  const waiting = task({ id: "anterior" });
  const [other] = compareSpecs(
    fields({
      alsoTo: ["codex"], schedule: { at: "2030-01-02T09:00", daily: true }, after: "anterior", autoRetry: 2, timeout: 30,
      criteria: "passa no CI", account: "claude-work", effort: "high",
    }),
    "rode", "/p", [], [waiting],
  );
  expect(other).toMatchObject({
    agent: "codex", start_at: new Date("2030-01-02T09:00").toISOString(), repeat_daily: true, after: "anterior",
    auto_retry: 2, timeout_secs: 1800, criteria: ["passa no CI"],
  });
  // O que é da outra CLI não vai.
  for (const key of ["model", "effort", "preset_id", "account"]) expect(other).not.toHaveProperty(key);
});
