import { expect, test } from "vitest";
import type { TaskWorktree } from "@/api";
import i18n from "./i18n";
import { worktreeLeft } from "./worktree-left";

const worktree = (commits: number, files: number, state: TaskWorktree["state"] = "active") =>
  ({ state, left: { pull: { number: 7, url: "" }, commits, files, head: "abc" } }) as TaskWorktree;

test("o que sobrou diz só o que há, no singular e no plural, nos dois idiomas", async () => {
  const say = (commits: number, files: number) => worktreeLeft(worktree(commits, files), i18n.t);
  await i18n.changeLanguage("pt-BR");
  expect(say(2, 1)).toBe("O PR #7 foi mesclado, mas a worktree tem 2 commits e 1 arquivo fora dele.");
  expect(say(1, 0)).toBe("O PR #7 foi mesclado, mas a worktree tem 1 commit fora dele.");
  expect(say(0, 3)).toBe("O PR #7 foi mesclado, mas a worktree tem 3 arquivos fora dele.");
  await i18n.changeLanguage("en");
  expect(say(1, 2)).toBe("PR #7 was merged, but the worktree has 1 commit and 2 files outside it.");
});

test("sem nada a dizer ou com a worktree encerrada, não há linha", () => {
  expect(worktreeLeft(null, i18n.t)).toBeNull();
  expect(worktreeLeft({ state: "active" } as TaskWorktree, i18n.t)).toBeNull();
  expect(worktreeLeft(worktree(1, 1, "merged"), i18n.t)).toBeNull();
});
