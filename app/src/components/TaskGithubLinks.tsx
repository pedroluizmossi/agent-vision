// Os pull requests e as issues do GitHub ligados à conversa (ADR 0069): o daemon os acha e consulta; aqui só se mostra,
// tira e liga. O PR da worktree tem o cartão dele (`TaskPullCard`) e não se repete.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CircleDotIcon, GitPullRequestIcon, LinkIcon, PlusIcon, RefreshCwIcon, XIcon } from "lucide-react";
import type { GithubLink, Task } from "@/api";
import { cx } from "@/lib/cx";
import { useGithubLinks } from "@/lib/daemon";
import { count } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { DetailGroup } from "./DetailGroup";

const STATE_TONE = { open: "text-running", merged: "text-completed", closed: "text-muted-fg" } as const;
const ICON = "text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none";

const linkUrl = (link: GithubLink) =>
  `https://github.com/${link.owner}/${link.repo}/${link.kind === "pull" ? "pull" : "issues"}/${link.number}`;

export function TaskGithubLinks({ task }: { task: Task }) {
  const { t } = useTranslation();
  const { set, refresh } = useGithubLinks(task.id);
  const [adding, setAdding] = useState(false);
  const [url, setUrl] = useState("");
  const { pull } = task;
  const links = (task.github_links ?? []).filter((link) => !link.hidden
    && !(pull && pull.number === link.number && `${pull.owner}/${pull.repo}`.toLowerCase() === `${link.owner}/${link.repo}`.toLowerCase()));
  if (links.length === 0) return null;
  const onError = (error: Error) => void toast.error(t("githubLinks.error"), { description: error.message });
  const busy = set.isPending || refresh.isPending;
  return (
    <DetailGroup id="github" label={t("githubLinks.title")} icon={LinkIcon} summary={count(links.length)}>
      <ul aria-label={t("githubLinks.title")} className="flex flex-col gap-2 text-sm">
        {links.map((link) => {
          const name = `${link.owner}/${link.repo}#${link.number}`;
          const Icon = link.kind === "pull" ? GitPullRequestIcon : CircleDotIcon;
          const { checks } = link;
          const ci = link.state !== "open" || !checks ? null
            : checks.failed > 0 ? <span className="text-failed">{t("pull.checksFailed", { count: checks.failed, formatted: count(checks.failed) })}</span>
              : checks.pending > 0 ? t("pull.checksPending", { count: checks.pending, formatted: count(checks.pending) })
                : checks.passed > 0 ? t("pull.checksPassed", { count: checks.passed, formatted: count(checks.passed) }) : null;
          return (
            <li key={name.toLowerCase()} className="flex min-w-0 items-start gap-2">
              <Icon aria-hidden className={cx("mt-0.5 size-3.5 shrink-0", link.state ? STATE_TONE[link.state] : "text-muted-fg")} />
              <div className="min-w-0 flex-1">
                <button type="button" onClick={() => void openExternal(linkUrl(link))} title={`${name}${link.title ? ` · ${link.title}` : ""}`}
                  className="focus-visible:outline-primary block max-w-full truncate rounded-sm text-start font-medium hover:underline focus-visible:outline-2">
                  <span className="sr-only">{t(`githubLinks.kind.${link.kind}`)} </span>
                  #{link.number} {link.title ?? `${link.owner}/${link.repo}`}
                </button>
                <p className="text-muted-fg text-xs">
                  <span className={link.state ? STATE_TONE[link.state] : undefined}>{t(!link.state ? "githubLinks.unknown" : link.kind === "pull" ? `pull.state.${link.state}` : `githubLinks.issueState.${link.state}`)}</span>
                  {ci && <> · {ci}</>}
                  {" · "}{link.owner}/{link.repo}
                  {" · "}{t(`githubLinks.origin.${link.kind}.${link.origin}`, { number: link.closed_by })}
                </p>
              </div>
              <Button aria-label={t("githubLinks.remove", { name })} title={t("githubLinks.remove", { name })} className={ICON} disabled={busy}
                onClick={() => set.mutate({ url: linkUrl(link), linked: false }, { onError })}>
                <XIcon aria-hidden className="size-3.5" />
              </Button>
            </li>
          );
        })}
      </ul>
      {adding && (
        <form className="flex gap-1" onSubmit={(event) => {
          event.preventDefault();
          if (url.trim() && !busy) set.mutate({ url: url.trim(), linked: true }, { onError, onSuccess: () => { setUrl(""); setAdding(false); } });
        }}>
          <input autoFocus aria-label={t("githubLinks.url")} placeholder="https://github.com/…" value={url} onChange={(e) => setUrl(e.target.value)}
            className="border-input min-w-0 flex-1 rounded-md border bg-transparent px-2 py-1 text-xs" />
          <Button type="submit" className="h-7 px-2 text-xs" disabled={!url.trim() || busy}>{t("githubLinks.save")}</Button>
        </form>
      )}
      <div className="flex items-center gap-1">
        <Button className="h-7 px-2 text-xs" aria-expanded={adding} onClick={() => setAdding(!adding)}>
          <PlusIcon aria-hidden className="size-3.5" /> {t("githubLinks.add")}
        </Button>
        <Button aria-label={t("githubLinks.refresh")} title={t("githubLinks.refresh")} className={ICON} disabled={busy}
          onClick={() => refresh.mutate(undefined, { onError })}>
          <RefreshCwIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
    </DetailGroup>
  );
}
