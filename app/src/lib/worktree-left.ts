import type { TFunction } from "i18next";
import type { TaskWorktree } from "@/api";

/** O que um pull request mesclado deixou de fora da worktree aberta, numa frase; `null` sem nada a dizer. */
export function worktreeLeft(worktree: TaskWorktree | null | undefined, t: TFunction): string | null {
  const left = worktree?.state === "active" ? worktree.left : undefined;
  if (!left) return null;
  const what = [
    left.commits > 0 && t("worktrees.left.commits", { count: left.commits }),
    left.files > 0 && t("worktrees.left.files", { count: left.files }),
  ].filter(Boolean).join(t("worktrees.left.and"));
  return t("worktrees.left", { number: left.pull.number, what });
}
