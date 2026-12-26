import { expect, test } from "vitest";
import type { Task } from "@/api";
import { backInProject } from "@/lib/worktree-end";
import { runDir } from "@/lib/run-command";

const wt = (state: string) => ({ state, dir: "/w/1" }) as Task["worktree"];
const chat = { agent: "claude_code", chat: true, parent_id: null, worktree: wt("merged") } as Task;

test("só o chat volta ao projeto, e só na CLI que troca de pasta", () => {
  const has = (agent: string) => agent === "claude_code";
  expect(backInProject(chat, has)).toBe(true);
  expect(backInProject({ ...chat, worktree: wt("active") }, has)).toBe(false);
  expect(backInProject({ ...chat, chat: false }, has)).toBe(false);
  expect(backInProject({ ...chat, parent_id: "x" }, has)).toBe(false);
  expect(backInProject({ ...chat, agent: "omp" }, has)).toBe(false);
});

test("a pasta do chat volta a ser a do projeto quando a worktree acaba", () => {
  expect(runDir({ cwd: "/p", chat: true, worktree: { dir: "/w/1", state: "active" } })).toBe("/w/1");
  expect(runDir({ cwd: "/p", chat: true, worktree: { dir: "/w/1", state: "discarded" } })).toBe("/p");
});
