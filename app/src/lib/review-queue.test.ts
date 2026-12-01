import { expect, test } from "vitest";
import type { Task, WorktreeCheck } from "@/api";
import { disputes, mergeBlock, splitReview } from "./review-queue";

const check = (task_id: string, paths: string[], extra: Partial<NonNullable<WorktreeCheck["check"]>> = {}, repo = "/loja"): WorktreeCheck => ({
  task_id, repo, error: null,
  check: { paths, files: paths.length, additions: 1, deletions: 0, target_branch: "main", conflicts: [], local_changes: [], ...extra },
});

test("o motivo que impede o merge, do mais grave ao mais leve", () => {
  expect(mergeBlock(undefined)).toBeNull();
  expect(mergeBlock(check("a", ["x"]))).toBeNull();
  expect(mergeBlock(check("a", ["x"], { conflicts: ["x"], local_changes: ["x"] }))).toBe("conflicts");
  expect(mergeBlock(check("a", ["x"], { local_changes: ["x"] }))).toBe("local");
  expect(mergeBlock(check("a", ["x"], { target_branch: null }))).toBe("detached");
  expect(mergeBlock(check("a", []))).toBe("empty");
  expect(mergeBlock({ task_id: "a", repo: "/loja", check: null, error: "sumiu" })).toBe("unreadable");
});

test("só worktrees do mesmo repositório disputam um arquivo", () => {
  const list = [check("a", ["x", "y"]), check("b", ["x", "x"]), check("c", ["x"]), check("d", ["y"], {}, "/outro")];
  expect(disputes(list)).toEqual([{ repo: "/loja", path: "x", tasks: ["a", "b", "c"] }]);
});

test("as com conflito saem das prontas e a ordem do daemon fica", () => {
  const tasks = ["a", "b", "c"].map((id) => ({ id }) as Task);
  const checks = new Map([["b", check("b", ["x"], { conflicts: ["x"] })], ["c", check("c", [])]]);
  const { ready, fix } = splitReview(tasks, checks);
  expect([ready.map((t) => t.id), fix.map((t) => t.id)]).toEqual([["a", "c"], ["b"]]);
});
