import { expect, test } from "vitest";
import type { TaskWorktree } from "@/api";
import i18n from "./i18n";
import { worktreeDelivery } from "./worktree-delivery";

const worktree = (commits: number, files: number, state: TaskWorktree["state"] = "active") =>
  ({ state, delivery: { pull: { number: 7, url: "" }, commits, files, head: "abc", turns: 1, at: "2027-01-01T00:00:00Z" } }) as TaskWorktree;

test("o que sobrou diz só o que há, no singular e no plural, nos dois idiomas", async () => {
  const say = (commits: number, files: number) => worktreeDelivery(worktree(commits, files), i18n.t)?.text;
  await i18n.changeLanguage("pt-BR");
  expect(say(2, 1)).toBe("O PR #7 foi mesclado, mas a worktree tem 2 commits e 1 arquivo fora dele.");
  expect(say(1, 0)).toBe("O PR #7 foi mesclado, mas a worktree tem 1 commit fora dele.");
  expect(say(0, 3)).toBe("O PR #7 foi mesclado, mas a worktree tem 3 arquivos fora dele.");
  await i18n.changeLanguage("en");
  expect(say(1, 2)).toBe("PR #7 was merged, but the worktree has 1 commit and 2 files outside it.");
});

test("a entregue diz que se encerra e o que adia, nos dois idiomas", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(worktreeDelivery(worktree(0, 0), i18n.t)).toEqual({ delivered: true, label: "Entregue", text: "O PR #7 foi mesclado. A tarefa se encerra um dia depois; uma mensagem nova adia." });
  await i18n.changeLanguage("en");
  expect(worktreeDelivery(worktree(0, 0), i18n.t)?.text).toBe("PR #7 was merged. The task closes a day later; a new message postpones it.");
});

test("sem nada a dizer ou com a worktree encerrada, não há linha", () => {
  expect(worktreeDelivery(null, i18n.t)).toBeNull();
  expect(worktreeDelivery({ state: "active" } as TaskWorktree, i18n.t)).toBeNull();
  expect(worktreeDelivery(worktree(1, 1, "merged"), i18n.t)).toBeNull();
});
