import { expect, test } from "vitest";
import type { Task } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { reviewBatches } from "./attention";

const task = (id: string, title: string, extra: Partial<Task> = {}) => ({ ...taskDefaults, id, title, prompt: title, cwd: "/a", status: "review", ...extra }) as Task;
const batches = (tasks: Task[], names: [string, string][] = []) =>
  reviewBatches(tasks, (t) => t.cwd, new Map(names)).map((b) => [b.title, b.rows.map((r) => r.name)]);

test("o começo do título junta o lote, só dentro do mesmo projeto", () => {
  expect(batches([
    task("1", "Caça a bugs: a loja"), task("2", "Melhoria no app: o mapa"), task("3", "Caça a bugs: o caixa"),
    task("4", "Caça a bugs: outro", { cwd: "/b" }),
  ])).toEqual([
    ["Caça a bugs", ["a loja", "o caixa"]],
    [null, ["Melhoria no app: o mapa"]],
    [null, ["Caça a bugs: outro"]],
  ]);
});

test("o tipo do commit não é um lote", () => {
  expect(batches([task("1", "fix: a"), task("2", "fix: b")])).toEqual([[null, ["fix: a"]], [null, ["fix: b"]]]);
});

test("sem título em comum, junta o que a mesma conversa delegou, com o nome dela", () => {
  const child = { root_id: "r", parent_id: "r" };
  const rows = [task("1", "um", child), task("2", "dois", child), task("3", "três", { root_id: "x", parent_id: "x" })];
  expect(batches(rows, [["r", "Refazer a loja"]])).toEqual([["Refazer a loja", ["um", "dois"]], [null, ["três"]]]);
  expect(batches(rows)).toHaveLength(3);
});
