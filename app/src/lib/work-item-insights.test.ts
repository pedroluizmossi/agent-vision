import { expect, test } from "vitest";
import type { Task } from "@/api";
import { workItemInsights, type WorkItemInsightBacklogEntry, type WorkItemInsightDraft } from "@/lib/work-item-insights";
import { taskDefaults } from "@/test/fixtures";

function draft(fields: Partial<WorkItemInsightDraft> = {}): WorkItemInsightDraft {
  return { kind: "task", title: "Publicar relatório", criteria: "Relatório disponível", dependencies: [], children: [], ...fields };
}

function item(id: string, fields: Partial<WorkItemInsightBacklogEntry> = {}): WorkItemInsightBacklogEntry {
  return { id, title: id, kind: "task", status: "open", parent_id: null, dependencies: [], execution_id: null, ...fields };
}

test("aponta a lacuna quando os critérios só têm espaços e quebras de linha", () => {
  expect(workItemInsights({ draft: draft({ criteria: " \n\t " }), backlog: [] })).toEqual([
    { kind: "missing_criteria" },
  ]);
});

test.each([
  { kind: "feature", childKind: "task", otherKind: "feature" },
  { kind: "epic", childKind: "feature", otherKind: "task" },
] as const)("considera filhos em rascunho e no backlog para a lacuna de $kind", ({ kind, childKind, otherKind }) => {
  const backlog = [item("outro-pai", { kind: childKind, parent_id: "outro" }), item("tipo-incorreto", { kind: otherKind, parent_id: "pai" })];
  expect(workItemInsights({ draft: draft({ kind }), backlog, itemId: "pai" })).toEqual([
    { kind: "missing_children", childKind },
  ]);
  expect(workItemInsights({ draft: draft({ kind, children: [{ kind: childKind, title: " \n\t " }] }), backlog })).toEqual([
    { kind: "missing_children", childKind },
  ]);
  expect(workItemInsights({ draft: draft({ kind, children: [{ kind: childKind, title: "Novo filho" }] }), backlog })).toEqual([]);
  expect(workItemInsights({ draft: draft({ kind }), backlog: [...backlog, item("filho", { kind: childKind, parent_id: "pai" })], itemId: "pai" })).toEqual([
    { kind: "children_progress", children: { open: 1 }, grandchildren: {} },
  ]);
});

test("lista tarefas dependentes e dependências do rascunho ainda não aceitas", () => {
  const backlog = [
    item("atual", { dependencies: ["anterior"] }),
    item("dependente", { title: "Enviar relatório", dependencies: ["atual"] }),
    item("feature", { kind: "feature", dependencies: ["atual"] }),
    item("pendente", { title: "Revisar dados", status: "in_review" }),
    item("pronta", { status: "accepted" }),
    item("anterior"),
    item("filho", { parent_id: "atual" }),
  ];
  const dependencies = ["pendente", "pronta", "feature", "pendente"];
  expect(workItemInsights({ draft: draft({ dependencies }), backlog, itemId: "atual" })).toEqual([
    { kind: "dependents", items: [{ id: "dependente", title: "Enviar relatório" }] },
    { kind: "pending_dependencies", items: [{ id: "pendente", title: "Revisar dados", status: "in_review" }] },
  ]);
  expect(workItemInsights({ draft: draft({ dependencies }), backlog })).toEqual([
    { kind: "pending_dependencies", items: [{ id: "pendente", title: "Revisar dados", status: "in_review" }] },
  ]);
});

test("conta filhos e netos do épico por status e omite os vínculos reservados às tarefas", () => {
  const backlog = [
    item("feature-1", { kind: "feature", parent_id: "epico", status: "in_progress" }),
    item("feature-2", { kind: "feature", parent_id: "epico", status: "accepted" }),
    item("tarefa-1", { parent_id: "feature-1", status: "waiting", dependencies: ["epico"] }),
    item("tarefa-2", { parent_id: "feature-1", status: "waiting" }),
    item("tarefa-3", { parent_id: "feature-2", status: "accepted" }),
    item("tarefa-4", { parent_id: "outra-feature" }),
  ];
  expect(workItemInsights({ draft: draft({ kind: "epic", dependencies: ["tarefa-1"], children: [{ kind: "feature", title: "Nova feature" }] }), backlog, itemId: "epico" })).toEqual([
    { kind: "children_progress", children: { in_progress: 1, accepted: 1 }, grandchildren: { waiting: 2, accepted: 1 } },
  ]);
  expect(workItemInsights({ draft: draft({ kind: "feature", dependencies: ["tarefa-4"] }), backlog, itemId: "feature-1" })).toEqual([
    { kind: "children_progress", children: { waiting: 2 }, grandchildren: {} },
  ]);
});

test("aponta títulos equivalentes do mesmo tipo ignorando o próprio item, acentos e caixa", () => {
  const backlog = [
    item("atual", { title: "Publicar relatório" }),
    item("duplicado", { title: " PUBLICAR  RELATORIO " }),
    item("feature", { kind: "feature", title: "Publicar relatório" }),
    item("outro", { title: "Revisar relatório mensal" }),
  ];
  expect(workItemInsights({ draft: draft(), backlog, itemId: "atual" })).toEqual([
    { kind: "possible_duplicates", items: [{ id: "duplicado", title: " PUBLICAR  RELATORIO " }] },
  ]);
});

test.each([
  { title: "Publicar relatório", candidate: "Publicar relatório mensal" },
  { title: "Publicar o relatório mensal", candidate: "Publicar relatório mensal" },
  { title: "Login: OAuth.", candidate: "Login OAuth" },
  { title: "Deploy the version 123 and notify", candidate: "Notify version 123 deploy" },
  { title: "Publicar relatório mensal vendas Brasil", candidate: "relatório vendas mensal Publicar Portugal" },
])("aponta \"$title\" e \"$candidate\" como possíveis duplicados", ({ title, candidate }) => {
  expect(workItemInsights({ draft: draft({ title }), backlog: [item("candidato", { title: candidate })] })).toEqual([
    { kind: "possible_duplicates", items: [{ id: "candidato", title: candidate }] },
  ]);
});

test.each([
  { title: "Publicar API", candidate: "Documentar API" },
  { title: "Login", candidate: "Login OAuth" },
  { title: "Publicar relatório mensal vendas", candidate: "Publicar relatório mensal estoque" },
  { title: "o de", candidate: "um para" },
  { title: "Corrigir bug 42", candidate: "Corrigir bug 7" },
  { title: "Ajustar UI", candidate: "Ajustar UX" },
])("ignora \"$candidate\" ao procurar duplicados de \"$title\"", ({ title, candidate }) => {
  expect(workItemInsights({ draft: draft({ title }), backlog: [item("candidato", { title: candidate })] })).toEqual([]);
});

test("devolve lista vazia sem insights e evita duplicados de título vazio", () => {
  expect(workItemInsights({ draft: draft(), backlog: [] })).toEqual([]);
  expect(workItemInsights({ draft: draft({ title: "  \t" }), backlog: [item("vazio", { title: "" })] })).toEqual([]);
});

const startedAt = "2026-11-29T12:00:00.000Z";
const now = Date.parse("2026-11-29T12:00:04.000Z");

function execution(id: string, fields: Partial<Task> = {}): Task {
  return {
    ...taskDefaults,
    id, agent: "codex", prompt: id, cwd: "/projeto", autonomy: "edit", status: "completed",
    created_at: startedAt, started_at: startedAt, finished_at: "2026-11-29T12:00:01.001Z",
    exit_code: 0, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
    ...fields,
  };
}

test.each([
  { kind: "task", itemId: "tarefa", spent: 1, api: 0.25, durationMs: 1001, count: 1 },
  { kind: "feature", itemId: "feature", spent: 1, api: 2.25, durationMs: 5001, count: 2 },
  { kind: "epic", itemId: "epico", spent: 5, api: 2.25, durationMs: 7001, count: 3 },
] as const)("soma custo e duração das execuções para $kind", ({ kind, itemId, spent, api, durationMs, count }) => {
  const backlog = [
    item("epico", { kind: "epic", execution_id: "exec-epico" }),
    item("feature", { kind: "feature", parent_id: "epico", execution_id: "exec-feature" }),
    item("tarefa", { parent_id: "feature", execution_id: "exec-tarefa" }),
    item("removida", { parent_id: "feature", execution_id: "exec-removida" }),
    item("avulsa", { execution_id: "exec-avulsa" }),
  ];
  const byId = new Map([
    execution("exec-tarefa", { cost_usd: 1, api_equivalent_usd: 0.25 }),
    execution("exec-feature", { status: "running", finished_at: null, api_equivalent_usd: 2 }),
    execution("exec-epico", { cost_usd: 4, finished_at: "2026-11-29T12:00:02.000Z" }),
    execution("exec-avulsa", { cost_usd: 10 }),
  ].map((task) => [task.id, task]));
  expect(workItemInsights({ draft: draft({ kind }), backlog, itemId, executions: { byId, now, complete: true } }).find((insight) => insight.kind === "runs"))
    .toEqual({ kind: "runs", cost: { spent, api, estimated: false }, durationMs, count, missing: 0 });
});

test("segue descendentes sem execução própria e soma uma única vez cada execução disponível", () => {
  const task = execution("exec-tarefa", { cost_usd: 1, api_equivalent_usd: 2 });
  const backlog = [
    item("epico", { kind: "epic" }),
    item("feature", { kind: "feature", parent_id: "epico" }),
    item("tarefa", { parent_id: "feature", execution_id: task.id }),
    item("mesma-execucao", { parent_id: "feature", execution_id: task.id }),
  ];
  const insights = workItemInsights({
    draft: draft({ kind: "epic" }), backlog, itemId: "epico",
    executions: { byId: new Map([[task.id, task]]), now, complete: true },
  });
  expect(insights).toContainEqual({ kind: "runs", cost: { spent: 1, api: 2, estimated: false }, durationMs: 1001, count: 1, missing: 0 });
});

test.each([null, "exec-removida"])("omite o insight de execuções quando o único vínculo é %s", (execution_id) => {
  const task = execution("exec-avulsa", { cost_usd: 3 });
  const backlog = [item("tarefa", { execution_id }), item("avulsa", { execution_id: task.id })];
  expect(workItemInsights({
    draft: draft(), backlog, itemId: "tarefa", executions: { byId: new Map([[task.id, task]]), now, complete: true },
  })).toEqual([]);
});

function runs(tasks: Task[], linked: string[], complete: boolean) {
  const backlog = linked.map((execution_id, index) => item(`tarefa-${index}`, { parent_id: "feature", execution_id }));
  return workItemInsights({
    draft: draft({ kind: "feature" }), backlog, itemId: "feature",
    executions: { byId: new Map(tasks.map((task) => [task.id, task])), now, complete },
  }).find((insight) => insight.kind === "runs");
}

test("conta uma vez cada execução não encontrada enquanto a lista está incompleta", () => {
  const found = execution("a", { cost_usd: 1 });
  expect(runs([found], ["a", "b", "b", "c"], false)).toMatchObject({ count: 1, missing: 2, durationMs: 1001 });
  expect(runs([], ["b"], false)).toEqual({
    kind: "runs", cost: { spent: null, api: null, estimated: false }, durationMs: null, count: 0, missing: 1,
  });
  expect(runs([found], ["a"], false)).toMatchObject({ count: 1, missing: 0 });
  expect(runs([found], ["a", "b"], true)).toMatchObject({ count: 1, missing: 0 });
});

test("mantém desconhecidos custo e duração sem valor e soma só os conhecidos", () => {
  const unknown = execution("a", { started_at: null, finished_at: null });
  expect(runs([unknown], ["a"], true)).toMatchObject({ cost: { spent: null, api: null }, durationMs: null, count: 1 });
  expect(runs([unknown, execution("b", { cost_usd: 2 })], ["a", "b"], true))
    .toMatchObject({ cost: { spent: 2, api: null }, durationMs: 1001, count: 2 });
  expect(runs([execution("c", { cost_usd: 0 })], ["c"], true)).toMatchObject({ cost: { spent: 0 } });
});

test("a soma só é estimada quando algum gasto conhecido foi estimado", () => {
  const informed = execution("a", { cost_usd: 2 });
  expect(runs([informed, execution("b", { cost_usd: 1, cost_estimated: true })], ["a", "b"], true))
    .toMatchObject({ cost: { spent: 3, estimated: true } });
  expect(runs([informed, execution("b", { cost_estimated: true })], ["a", "b"], true))
    .toMatchObject({ cost: { spent: 2, estimated: false } });
});
