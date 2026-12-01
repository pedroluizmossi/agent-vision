import { describe, expect, it } from "vitest";
import type { PlannedWorkItem } from "@/api";
import { cardWork, canExecute, indexWork, matchWork, needsAttention, trimTrail, workOf, workPath, workTree } from "./planned-work";

const item = (over: Partial<PlannedWorkItem> & Pick<PlannedWorkItem, "id" | "kind">): PlannedWorkItem => ({
  project_id: "p", title: over.id, description: "", parent_id: null, criteria: [], dependencies: [],
  review_required: false, integration_required: false, status: "open", execution_id: null, note: null,
  evidence: [], accepted_at: null, revision: 1, ...over,
});

const epic = item({ id: "epic", kind: "epic", title: "Busca" });
const feature = item({ id: "feature", kind: "feature", parent_id: "epic", title: "Índice" });
const task = item({ id: "task", kind: "task", parent_id: "feature", title: "Criar índice" });
const index = indexWork({ items: [epic, feature, task], executions: [{ execution_id: "run", item_id: "task" }], links: [] });

describe("planejamento fora do backlog", () => {
  it("acha o item da execução e o do auxiliar pela raiz", () => {
    expect(workOf(index, { id: "run" })?.id).toBe("task");
    expect(workOf(index, { id: "ajudante", root_id: "run" })?.id).toBe("task");
    expect(workOf(index, { id: "avulsa", root_id: null })).toBeUndefined();
  });

  it("monta o caminho do épico ao item e corta conforme a configuração", () => {
    const path = workPath(index, task);
    expect(path.map((w) => w.id)).toEqual(["epic", "feature", "task"]);
    expect(trimTrail(path, "parent").map((w) => w.id)).toEqual(["feature", "task"]);
    expect(trimTrail(path, "off")).toEqual([]);
  });

  it("não se perde num ciclo de pais", () => {
    const a = item({ id: "a", kind: "feature", parent_id: "b" });
    const b = item({ id: "b", kind: "epic", parent_id: "a" });
    expect(workPath(indexWork({ items: [a, b], executions: [], links: [] }), a).map((w) => w.id)).toEqual(["b", "a"]);
  });

  it("o cartão mostra a feature da tarefa planejada", () => {
    expect(cardWork(index, task).id).toBe("feature");
    expect(cardWork(index, feature).id).toBe("feature");
  });

  it("esconde aceitos sem filho em aberto, mas guarda o pai de um filho aberto", () => {
    const accepted = [{ ...epic, status: "accepted" as const }, feature, { ...task, status: "accepted" as const }];
    const tree = workTree(accepted, "p", { accepted: false });
    expect(tree.map((n) => n.item.id)).toEqual(["epic"]);
    expect(tree[0]!.children.map((n) => n.item.id)).toEqual(["feature"]);
    expect(tree[0]!.children[0]!.children).toEqual([]);
    expect(workTree(accepted, "p", { accepted: true })[0]!.children[0]!.children).toHaveLength(1);
    expect(workTree(accepted, "outro", { accepted: true })).toEqual([]);
  });

  it("separa o que espera alguém e busca sem acento", () => {
    expect(needsAttention([task, { ...feature, status: "in_review" }]).map((w) => w.id)).toEqual(["feature"]);
    expect(matchWork([epic, feature, task], "indice criar").map((w) => w.id)).toEqual(["task"]);
    expect(matchWork([epic], "  ")).toEqual([]);
  });
});

describe("árvore do Plano e execução", () => {
  it("junta projetos, mantém ancestrais na busca e o item aceito que está aberto", () => {
    const other = item({ id: "outro", kind: "task", project_id: "q" });
    const done = item({ id: "feita", kind: "task", parent_id: "feature", status: "accepted", title: "Antigo" });
    const all = [epic, feature, task, done, other];
    expect(workTree(all, undefined, { accepted: true }).map((n) => n.item.id)).toEqual(["epic", "outro"]);
    const found = workTree(all, undefined, { accepted: false, q: "criar" });
    expect(found.map((n) => n.item.id)).toEqual(["epic"]);
    expect(found[0].children[0].children.map((n) => n.item.id)).toEqual(["task"]);
    const kept = workTree(all, "p", { accepted: false, keep: "feita" });
    expect(kept[0].children[0].children.map((n) => n.item.id)).toEqual(["task", "feita"]);
  });

  it("quem diz se o item aceita execução é o daemon", () => {
    expect(canExecute(task)).toBe(true);
    expect(canExecute({ ...task, blocked: "dependencies" })).toBe(false);
  });
});
