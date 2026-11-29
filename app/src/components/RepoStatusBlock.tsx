import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { RefreshCwIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { needsAttention, useGithubStatus } from "@/lib/github-status";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { GithubStatusError, RepoStatusSummary } from "./RepoStatusSummary";

export function RepoStatusBlock() {
  const { t } = useTranslation();
  const { repoStatusOnlyAttention } = useUserSettings();
  const update = useUpdateUserSettings();
  const { data, error, isPending, isFetching, refresh } = useGithubStatus();
  const repos = data?.filter((repo) => !repoStatusOnlyAttention || repo.github.error || needsAttention(repo)) ?? [];
  // Os que o filtro "só o que pede atenção" escondeu: o bloco diz quantos, para não parecer que sumiram.
  const hidden = (data?.length ?? 0) - repos.length;
  const calm = data?.filter((repo) => !repo.github.error && !needsAttention(repo)).length ?? 0;
  const title = t("home.repoStatus");
  const refreshLabel = t("home.repoStatus.refresh");

  return (
    <section aria-label={title} className="min-w-0">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{title}</h2>
        <Button
          aria-label={refreshLabel}
          title={refreshLabel}
          disabled={isFetching}
          focusableWhenDisabled
          pendingAnnouncement={t("home.repoStatus.loading")}
          onClick={refresh}
        >
          <RefreshCwIcon aria-hidden className={isFetching ? "motion-safe:animate-spin" : undefined} />
        </Button>
      </div>
      {error && <GithubStatusError error={error} />}
      {!error && repos.length === 0 && (
        <p role="status" className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">
          {t(isPending ? "home.repoStatus.loading" : data?.length ? "home.repoStatus.clear" : "home.repoStatus.empty")}
        </p>
      )}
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
      {!error && (hidden > 0 || (!repoStatusOnlyAttention && calm > 0)) && (
        <div className="text-muted-fg mt-1.5 flex flex-wrap items-center justify-between gap-x-2 text-xs">
          <span>{hidden > 0 ? t("home.repoStatus.hidden", { count: hidden }) : null}</span>
          <Button
            onClick={() => update({ repoStatusOnlyAttention: hidden === 0 })}
            className="text-muted-fg h-auto border-transparent bg-transparent px-1 py-0.5 text-xs shadow-none"
          >
            {t(hidden > 0 ? "home.repoStatus.showAll" : "home.repoStatus.onlyAttention")}
          </Button>
        </div>
      )}
    </section>
  );
}
