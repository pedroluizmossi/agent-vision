import { useTranslation } from "react-i18next";
import { GitBranchIcon } from "lucide-react";
import type { GitInfo, Project } from "@/api";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { samePath } from "@/lib/paths";

/** `large`: tamanho dos blocos de repositório (visão geral e projeto); a barra lateral usa o compacto. */
export function LocalGitSummary({ project, git, large = false }: {
  project: Project;
  git: GitInfo | null | undefined;
  large?: boolean;
}) {
  const { t } = useTranslation();
  const text = large ? "text-sm" : "text-xs";
  if (!git) return <span className={cx("text-muted-fg block truncate", text)}>{project.path}</span>;

  const changes = git.staged + git.unstaged + git.untracked + git.conflicted;
  const ref = git.branch ?? (git.head ? t("sidebar.git.detached", { id: git.head.short_id }) : t("sidebar.git.noBranch"));
  const details = [
    project.path,
    git.root && !samePath(git.root, project.path) && t("sidebar.git.root", { root: git.root }),
    git.head && t("sidebar.git.lastCommit", { id: git.head.short_id, summary: git.head.summary }),
    changes === 0
      ? t("sidebar.git.clean")
      : [
          git.staged && t("sidebar.git.staged", { count: git.staged }),
          git.unstaged && t("sidebar.git.unstaged", { count: git.unstaged }),
          git.untracked && t("sidebar.git.untracked", { count: git.untracked }),
          git.conflicted && t("sidebar.git.conflicted", { count: git.conflicted }),
        ].filter(Boolean).join(" · "),
    git.upstream && t("sidebar.git.upstream", { upstream: git.upstream, ahead: git.ahead, behind: git.behind }),
  ].filter(Boolean).join("\n");

  return (
    <span data-git title={details} className={cx("text-muted-fg flex min-w-0 items-center gap-1.5", text)}>
      <span className="sr-only">{details}</span>
      <GitBranchIcon aria-hidden className={cx("shrink-0", large ? "size-4" : "size-3")} />
      <span aria-hidden className="min-w-0 truncate font-mono">{ref}</span>
      {changes > 0 && (
        <span aria-hidden className={cx("shrink-0 tabular-nums", git.conflicted ? "text-failed" : "text-cancelled")}>
          ±{count(changes)}
        </span>
      )}
      {git.ahead > 0 && <span aria-hidden className="shrink-0 tabular-nums">↑{count(git.ahead)}</span>}
      {git.behind > 0 && <span aria-hidden className="shrink-0 tabular-nums">↓{count(git.behind)}</span>}
    </span>
  );
}
