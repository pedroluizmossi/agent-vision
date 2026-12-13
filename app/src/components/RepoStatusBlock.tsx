import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { RefreshCwIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { needsAttention, useGithubStatus } from "@/lib/github-status";
import { GithubStatusError, RepoStatusSummary } from "./RepoStatusSummary";
import { defineControl } from "@/lib/control-actions";

const refreshAction = defineControl("repoStatusBlock.refresh", "contextMenu.actions");


export function RepoStatusBlock() {
  const { t } = useTranslation();
  const { data, error, isFetching, refresh } = useGithubStatus();
  const repos = data?.filter((repo) => repo.github.error || needsAttention(repo)) ?? [];
  const title = t("home.repoStatus");
  const refreshLabel = t("home.repoStatus.refresh");

  if (!error && !repos.length) return null;
  return (
    <section aria-label={title} className="min-w-0">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{title}</h2>
        <Button
          aria-label={refreshLabel}
          title={refreshLabel}
          focusableWhenDisabled
          pendingAnnouncement={t("home.repoStatus.loading")}
          {...refreshAction.button(refresh, { disabled: isFetching })}
        >
          <RefreshCwIcon aria-hidden className={isFetching ? "motion-safe:animate-spin" : undefined} />
        </Button>
      </div>
      {error && <GithubStatusError error={error} />}
      {repos.length > 0 && (
        <ul className="mt-2 flex flex-col gap-1.5">
          {repos.map((repo) => (
            <li key={repo.project.id} className="border-line flex min-w-0 flex-col gap-1 rounded-lg border px-3 py-2">
              <Link to="/projects/$projectId" params={{ projectId: repo.project.id }} className="min-w-0 truncate text-sm font-medium">
                {repo.project.name}
              </Link>
              <RepoStatusSummary repo={repo} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
