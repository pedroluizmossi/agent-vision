import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { CircleDotIcon, GitPullRequestIcon, GitPullRequestClosedIcon, MessageSquareIcon, UserRoundIcon } from "lucide-react";
import { ApiError, type CiState, type ProjectRepoStatus } from "@/api";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { LocalGitSummary } from "./LocalGitSummary";

const CI_COLOR: Record<CiState, string> = {
  success: "bg-completed/15 text-completed",
  failure: "bg-failed/15 text-failed",
  pending: "bg-running/15 text-running",
  none: "bg-muted text-muted-fg",
};

export function GithubStatusError({ error, partial = false }: { error: string | Error; partial?: boolean }) {
  const { t } = useTranslation();
  const message = typeof error === "string" ? error : error.message;
  const auth = (error instanceof ApiError && error.status === 401)
    || /\b401\b|unauthorized|(?:bad|invalid) credentials|invalid token|not logged in|log in|gh auth login|gh_token|authenticat/i.test(message);
  const hasHostCommand = /\bgh auth login --hostname(?:\s+|=)\S/i.test(message);
  return (
    <p role="alert" className="text-failed break-words text-xs">
      <span className="block font-medium">{t(partial ? "home.repoStatus.partialError" : "home.repoStatus.error")}</span>
      {message}
      {auth && !hasHostCommand && (
        <span className="block">{t("home.repoStatus.authHint", { command: "gh auth login" })}</span>
      )}
    </p>
  );
}

export function RepoStatusSummary({ repo: { project, git, github } }: { repo: ProjectRepoStatus }) {
  const { t } = useTranslation();
  const baseUrl = externalHttpsUrl(github.url);
  const metrics = [
    { key: "prs", value: github.open_prs, Icon: GitPullRequestIcon, page: "pulls", query: "is:pr is:open" },
    { key: "mine", value: github.my_prs, Icon: UserRoundIcon, page: "pulls", query: "is:pr is:open author:@me" },
    { key: "failing", value: github.my_prs_failing, Icon: GitPullRequestClosedIcon, page: "pulls", query: "is:pr is:open author:@me status:failure" },
    { key: "reviews", value: github.review_requested, Icon: MessageSquareIcon, page: "pulls", query: "is:pr is:open review-requested:@me" },
    { key: "issues", value: github.open_issues, Icon: CircleDotIcon, page: "issues", query: "is:issue is:open" },
  ];
  const visibleMetrics = github.error ? metrics.filter(({ value }) => value > 0) : metrics;
  const showCi = !github.error || github.ci !== "none";
  const hasRepoData = Boolean(github.default_branch || github.pushed_at || showCi || visibleMetrics.length);
  const ciClass = cx("inline-flex shrink-0 items-center gap-1.5 rounded-pill px-2 py-0.5 text-xs font-medium", CI_COLOR[github.ci]);
  const ciLabel = t(`home.repoStatus.ci.${github.ci}`);
  const ciContent = <><span aria-hidden className="size-2 shrink-0 rounded-pill bg-current" />{ciLabel}</>;
  const ciUrl = externalHttpsUrl(github.ci_url);

  return (
    <div className="flex min-w-0 flex-col gap-1">
      {github.error && <GithubStatusError error={github.error} partial={hasRepoData} />}
      {(showCi || visibleMetrics.length > 0) && (
        <div className="text-muted-fg flex flex-wrap items-center gap-x-2.5 gap-y-1 text-sm">
          {showCi && (ciUrl ? <RepoLink url={ciUrl} label={ciLabel} className={ciClass}>{ciContent}</RepoLink>
            : <span className={ciClass}>{ciContent}</span>)}
          {visibleMetrics.map(({ key, value, Icon, page, query }) => {
            const label = t(`home.repoStatus.${key}`, { count: value });
            const url = baseUrl && new URL(baseUrl);
            if (url) {
              url.pathname = `${url.pathname.replace(/\/+$/, "")}/${page}`;
              url.search = new URLSearchParams({ q: query }).toString();
              url.hash = "";
            }
            const style = cx("inline-flex items-center gap-1 tabular-nums", key === "failing" && value > 0 && "text-failed");
            const metric = <><Icon aria-hidden className="size-4" /><span aria-hidden>{count(value)}</span></>;
            return url ? (
              <RepoLink key={key} url={url} label={label} className={style}>{metric}</RepoLink>
            ) : (
              <span key={key} title={label} className={style}><span className="sr-only">{label}</span>{metric}</span>
            );
          })}
        </div>
      )}
      {git && <LocalGitSummary project={project} git={git} large />}
    </div>
  );
}

function RepoLink({ url, label, className, children }: { url: URL; label: string; className: string; children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <a
      href={url.href}
      target="_blank"
      rel="noopener noreferrer"
      aria-label={label}
      title={label}
      className={cx("no-underline hover:underline", className)}
      onClick={(event) => {
        if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        void openExternal(url.href).catch((error: Error) =>
          toast.error(t("home.repoStatus.openError"), { description: error.message }),
        );
      }}
    >
      {children}
    </a>
  );
}
