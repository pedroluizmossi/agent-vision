import { expect, test } from "vitest";
import { workItemInsights, type WorkItemInsightBacklogEntry, type WorkItemInsightDraft } from "@/lib/work-item-insights";

function draft(fields: Partial<WorkItemInsightDraft> = {}): WorkItemInsightDraft {
  return { kind: "task", title: "Publicar relatório", criteria: "Relatório disponível", dependencies: [], children: [], ...fields };
}

function item(id: string, fields: Partial<WorkItemInsightBacklogEntry> = {}): WorkItemInsightBacklogEntry {
  return { id, title: id, kind: "task", status: "open", parent_id: null, dependencies: [], ...fields };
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
  expect(workItemInsights({ draft: draft({ kind, children: [{ kind: childKind }] }), backlog })).toEqual([]);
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
  expect(workItemInsights({ draft: draft({ kind: "epic", dependencies: ["tarefa-1"], children: [{ kind: "feature" }] }), backlog, itemId: "epico" })).toEqual([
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
    item("outro", { title: "Publicar relatório mensal" }),
  ];
  expect(workItemInsights({ draft: draft(), backlog, itemId: "atual" })).toEqual([
    { kind: "possible_duplicates", items: [{ id: "duplicado", title: " PUBLICAR  RELATORIO " }] },
  ]);
});

test("devolve lista vazia sem insights e evita duplicados de título vazio", () => {
  expect(workItemInsights({ draft: draft(), backlog: [] })).toEqual([]);
  expect(workItemInsights({ draft: draft({ title: "  \t" }), backlog: [item("vazio", { title: "" })] })).toEqual([]);
});
