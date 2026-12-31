import { describe, expect, test } from "vitest";
import type { Task } from "@/api";
import { aggregateStatus, branchIds, buildTaskTree, countStatuses, nestSubtasks, summarizeTree, childProgress, openDeliveries, treeMs } from "./task-tree";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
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
    expect(countStatuses(tree)).toEqual({ ...taskCountsDefaults, running: 1, completed: 2, failed: 1 });
    expect(branchIds(tree)).toEqual(["raiz", "a"]);
  });
});

describe("summarizeTree", () => {
  test("soma o custo da árvore e conta só as subtarefas", () => {
    const summary = summarizeTree([root, a, b, a1], root);
    expect(summary?.cost).toBeCloseTo(0.6);
    expect(summary?.total).toBe(3);
    expect(summary?.done).toBe(2);
    expect(summary?.counts).toEqual({ ...taskCountsDefaults, completed: 2, failed: 1 });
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

describe("aggregateStatus", () => {
  test("rodando vence falha, falha vence concluída, e vazio não tem estado", () => {
    expect(aggregateStatus([])).toBeNull();
    expect(aggregateStatus([a, b, make("q", { status: "queued" })])).toBe("running");
    expect(aggregateStatus([a, b])).toBe("failed");
    expect(aggregateStatus([a, a1])).toBe("completed");
    expect(aggregateStatus([a, make("v", { status: "review" })])).toBe("review");
    expect(aggregateStatus([b, make("w", { status: "waiting" })])).toBe("waiting");
    expect(aggregateStatus([make("w", { status: "waiting" }), make("k", { status: "blocked" })])).toBe("blocked");
    expect(aggregateStatus([a, make("c", { status: "cancelled" })])).toBe("cancelled");
  });
});

describe("nestSubtasks", () => {
  test("põe filhos e netos dentro da raiz, na ordem da lista", () => {
    const solo = { ...base, id: "solo", root_id: null };
    const nested = nestSubtasks([solo, root, a, a1, b]);
    expect(nested.map((n) => n.task.id)).toEqual(["solo", "raiz"]);
    expect(nested[1].subtasks.map((t) => t.id)).toEqual(["a", "a1", "b"]);
    expect(nested[0].subtasks).toEqual([]);
  });

  test("sem a raiz, o neto fica com o pai; sem nenhum ancestral, fica solto", () => {
    expect(nestSubtasks([a, a1]).map((n) => [n.task.id, n.subtasks.map((t) => t.id)])).toEqual([["a", ["a1"]]]);
    expect(nestSubtasks([b, a1]).map((n) => n.task.id)).toEqual(["b", "a1"]);
  });

  test("sem a raiz, o bisneto fica com o ancestral mais alto da lista, e não some", () => {
    const deep = { ...a1, id: "a11", parent_id: "a1" };
    expect(nestSubtasks([deep, a, a1]).map((n) => [n.task.id, n.subtasks.map((t) => t.id)])).toEqual([["a", ["a11", "a1"]]]);
  });
});

test("o andamento conta as filhas diretas que já acabaram, rodam ou esperam", () => {
  const kid = (id: string, status: Task["status"]) => make(id, { parent_id: "mae", status });
  const map = childProgress([kid("1", "review"), kid("2", "failed"), kid("3", "running"), kid("4", "queued"), kid("5", "waiting"), make("neta", { parent_id: "1" })]);
  expect(map.get("mae")).toEqual({ total: 5, settled: 2, running: 1, queued: 1 });
  expect(map.get("outra")).toBeUndefined();
});

test("o tempo da árvore vai do primeiro início ao último fim, ou até agora", () => {
  const at = (s: number) => new Date(Date.UTC(2026, 10, 24, 0, 0, s)).toISOString();
  const first = make("1", { status: "completed", started_at: at(0), finished_at: at(10) });
  const second = make("2", { status: "review", started_at: at(5), finished_at: at(30) });
  expect(treeMs([first, second], Date.parse(at(99)))).toBe(30_000);
  expect(treeMs([first, { ...second, status: "waiting" }], Date.parse(at(99)))).toBe(99_000);
  expect(treeMs([make("3", { status: "queued", started_at: null, finished_at: null })], 0)).toBeNull();
});

test("contam como em aberto as entregas que ainda não chegaram", () => {
  const states = ["pending", "ready", "sending", "held", "delivered", "read", "dropped"] as const;
  expect(openDeliveries(states.map((state) => ({ state })))).toBe(4);
});
