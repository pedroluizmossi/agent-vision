import { expect, test } from "vitest";
import type { FileDiff, Task } from "@/api";
import { changedLines, compareCandidates, compareIds, elapsedMs, mergeFiles, winners } from "@/lib/compare";

const base = { agent: "codex", cwd: "/p", autonomy: "edit", status: "completed", created_at: "", started_at: null, finished_at: null, exit_code: 0, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1 } as const;
const t = (id: string, prompt: string, extra: Partial<Task> = {}): Task => ({ ...base, id, prompt, ...extra }) as Task;

test("candidatos: reenvios e mesmo prompt, sem subtarefas", () => {
  const a = t("a", "Corrigir login");
  const tasks = [a, t("b", "corrigir login "), t("c", "outra", { retry_of: "a" }), t("d", "corrigir login", { parent_id: "x" }), t("e", "nada")];
  expect(compareCandidates(a, tasks).map((x) => x.id)).toEqual(["b", "c"]);
});

const f = (path: string, additions = 1, deletions = 0): FileDiff => ({ path, old_path: null, change: "modified", additions, deletions, binary: false, truncated: false, patch: "" });

test("arquivos unidos de N tarefas, uma coluna por tarefa", () => {
  const rows = mergeFiles([[f("b.ts"), f("a.ts")], [f("a.ts", 4, 2), f("c.ts")], undefined, [f("a.ts")]]);
  expect(rows.map((x) => [x.path, x.touched])).toEqual([
    ["a.ts", 3],
    ["b.ts", 1],
    ["c.ts", 1],
  ]);
  expect(rows[0].diffs.map((d) => d?.additions)).toEqual([1, 4, undefined, 1]);
  expect(rows[2].diffs).toHaveLength(4);
  expect(changedLines([f("x", 3, 2), f("y", 1, 1)])).toBe(7);
});

test("ids da comparação: lista, links antigos a/b, sem repetidos e até quatro", () => {
  expect(compareIds({ ids: "x, y,,z" })).toEqual(["x", "y", "z"]);
  expect(compareIds({ a: "x", b: "y" })).toEqual(["x", "y"]);
  expect(compareIds({ ids: "x,y", a: "y", b: "w" })).toEqual(["x", "y", "w"]);
  expect(compareIds({ ids: "1,2,3,4,5" })).toEqual(["1", "2", "3", "4"]);
  expect(compareIds({})).toEqual([]);
});

test("vencedores: menor custo, tempo e linhas, com empate e sem medida", () => {
  expect(
    winners([
      { id: "a", cost: 0.8, ms: 1000, lines: 10 },
      { id: "b", cost: 0.3, ms: 5000, lines: 10 },
      { id: "c", cost: null, ms: null, lines: 40 },
    ]),
  ).toEqual({ cost: ["b"], time: ["a"], lines: ["a", "b"] });
  expect(winners([{ id: "a", cost: 1, ms: 1, lines: 1 }, { id: "b", cost: null, ms: null, lines: null }])).toEqual({ cost: [], time: [], lines: [] });
});

test("tempo só conta para tarefa que terminou", () => {
  expect(elapsedMs(t("a", "x", { started_at: "2026-11-24T00:00:00Z", finished_at: "2026-11-24T00:01:00Z" }))).toBe(60_000);
  expect(elapsedMs(t("a", "x", { started_at: "2026-11-24T00:00:00Z" }))).toBeNull();
});
