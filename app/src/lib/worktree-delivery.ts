import type { TFunction } from "i18next";
import type { TaskWorktree } from "@/api";

/** A worktree aberta diante do pull request mesclado dela: entregue, e se encerra sozinha, ou com algo de fora. `null` sem nada a dizer. */
export function worktreeDelivery(worktree: TaskWorktree | null | undefined, t: TFunction): { delivered: boolean; label: string; text: string } | null {
  const found = worktree?.state === "active" ? worktree.delivery : undefined;
  if (!found) return null;
  const { number } = found.pull;
  const what = [
    found.commits > 0 && t("worktrees.left.commits", { count: found.commits }),
    found.files > 0 && t("worktrees.left.files", { count: found.files }),
  ].filter(Boolean).join(t("worktrees.left.and"));
  return what
    ? { delivered: false, label: t("worktrees.left.label"), text: t("worktrees.left", { number, what }) }
    : { delivered: true, label: t("worktrees.delivered.label"), text: t("worktrees.delivered", { number }) };
}
