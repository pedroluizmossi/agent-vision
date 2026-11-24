import { describe, expect, test } from "vitest";
import type { Task } from "@/api";
import { branchIds, buildTaskTree, countStatuses, summarizeTree } from "./task-tree";

const base: Task = {
  id: "raiz",
  agent: "claude_code",
  prompt: "planeje",
  cwd: "/p",
  autonomy: "read_only",
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: 0.1,
  summary: null,
  retry_of: null,
  turns: 1,
};

const make = (id: string, extra: Partial<Task>): Task => ({ ...base, id, root_id: "raiz", ...extra });

const root = base;
const a = make("a", { parent_id: "raiz", cost_usd: 0.2, status: "completed", created_at: "2026-11-24T00:00:02Z" });
const b = make("b", { parent_id: "raiz", cost_usd: null, status: "failed", created_at: "2026-11-24T00:00:01Z" });
const a1 = make("a1", { parent_id: "a", cost_usd: 0.3, status: "completed" });

describe("buildTaskTree", () => {
  test("monta raiz, filhos e netos em ordem de criação", () => {
    const tree = buildTaskTree([a1, a, root, b], a1);
    expect(tree.task.id).toBe("raiz");
    expect(tree.children.map((n) => n.task.id)).toEqual(["b", "a"]);
    expect(tree.children[1].children.map((n) => n.task.id)).toEqual(["a1"]);
    expect(tree.size).toBe(4);
  });

  test("soma o custo por ramo e deixa nulo quando ninguém informou", () => {
    const tree = buildTaskTree([root, a, b, a1], root);
    expect(tree.branchCost).toBeCloseTo(0.6);
    const [nodeB, nodeA] = tree.children;
    expect(nodeA.branchCost).toBeCloseTo(0.5);
    expect(nodeB.branchCost).toBeNull();
  });

  test("a versão atual da tarefa vence a da lista", () => {
    const fresh = { ...a, status: "failed" as const, cost_usd: 1 };
    const tree = buildTaskTree([root, a, a1], fresh);
    expect(tree.children[0].task.status).toBe("failed");
    expect(tree.children[0].branchCost).toBeCloseTo(1.3);
  });

  test("sem a lista, a própria tarefa vira a raiz", () => {
    const tree = buildTaskTree([], a);
    expect(tree.task.id).toBe("a");
    expect(tree.size).toBe(1);
  });

  test("órfãs ficam penduradas na raiz", () => {
    const orphan = make("orfa", { parent_id: "sumiu" });
    const tree = buildTaskTree([root, orphan], root);
    expect(tree.children.map((n) => n.task.id)).toEqual(["orfa"]);
  });
});

describe("countStatuses e branchIds", () => {
  test("conta os estados do ramo e lista os nós com filhos", () => {
    const tree = buildTaskTree([root, a, b, a1], root);
    expect(countStatuses(tree)).toEqual({ queued: 0, running: 1, completed: 2, failed: 1, cancelled: 0 });
    expect(branchIds(tree)).toEqual(["raiz", "a"]);
  });
});

describe("summarizeTree", () => {
  test("soma o custo da árvore e conta só as subtarefas", () => {
    const summary = summarizeTree([root, a, b, a1], root);
    expect(summary?.cost).toBeCloseTo(0.6);
    expect(summary?.total).toBe(3);
    expect(summary?.done).toBe(2);
    expect(summary?.counts).toEqual({ queued: 0, running: 0, completed: 2, failed: 1, cancelled: 0 });
  });

  test("sem subtarefas, ou para uma subtarefa, não há resumo", () => {
    expect(summarizeTree([root], root)).toBeNull();
    expect(summarizeTree([], root)).toBeNull();
    expect(summarizeTree([root, a, a1], a)).toBeNull();
  });

  test("custo nulo quando ninguém na árvore informou", () => {
    const quiet = { ...root, cost_usd: null };
    expect(summarizeTree([quiet, b], quiet)?.cost).toBeNull();
  });
});
