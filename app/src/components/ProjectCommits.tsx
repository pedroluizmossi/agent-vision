import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { BotIcon, GitCommitHorizontalIcon } from "lucide-react";
import { api } from "@/api";
import { relative } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";

/** Histórico recente da branch do projeto, marcando os commits que vieram de tarefas mescladas. */
export function ProjectCommits({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const commits = useQuery({ queryKey: ["project-commits", projectId], queryFn: () => api.projectCommits(projectId), staleTime: 15_000 });
  if (!commits.data) return null;
  const now = Date.now();
  return (
    <section aria-labelledby="pv-commits" className="flex flex-col gap-2">
      <h2 id="pv-commits" className="text-sm font-medium">{t("projectCommits.title")}</h2>
      {commits.data.length === 0 ? <p className="text-muted-fg text-sm">{t("projectCommits.none")}</p> : (
        <ol className="flex flex-col gap-1.5 text-sm">
          {commits.data.map((commit) => (
            <li key={commit.id} className="flex min-w-0 items-center gap-2">
              <GitCommitHorizontalIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
              <code className="text-muted-fg shrink-0 text-xs">{commit.short_id}</code>
              <span className="min-w-0 flex-1 truncate" title={commit.summary}>{commit.summary}</span>
              {commit.task && (
                <Link to="/tasks/$taskId" params={{ taskId: commit.task.id }}
                  className="bg-primary/10 text-primary inline-flex max-w-48 shrink-0 items-center gap-1 rounded-pill px-2 py-px text-xs no-underline"
                  title={t("projectCommits.fromTask", { title: taskTitle(commit.task) })}>
                  <BotIcon aria-hidden className="size-3" />
                  <span className="truncate">{taskTitle(commit.task)}</span>
                </Link>
              )}
              <span className="text-muted-fg hidden shrink-0 text-xs sm:inline">{commit.author}</span>
              <span className="text-muted-fg shrink-0 text-xs">{relative(commit.time, now)}</span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
