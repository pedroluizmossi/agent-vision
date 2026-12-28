// O pull request de uma tarefa isolada no painel de detalhes (ADR 0038): abrir, o estado dele e do CI, levar as
// falhas ao agent e atualizar depois da correção. As regras de quando cada coisa vale são das ações
// (`lib/actions/tasks.ts`); o vínculo fica no daemon, em `task.pull`.
import { useTranslation } from "react-i18next";
import { ExternalLinkIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { usePullLink } from "@/lib/daemon";
import { canPublish } from "@/lib/actions/tasks";
import { cx } from "@/lib/cx";
import { useNow } from "@/hooks/use-now";
import { count, relative } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { ActionButton } from "./ActionButton";

const SMALL = "h-7 px-2 text-xs";
const STATE_TONE = { open: "text-running", merged: "text-completed", closed: "text-muted-fg" } as const;

export function TaskPullCard({ task }: { task: Task }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const pull = task.pull;
  if (!pull && !canPublish(task)) return null;
  const target = { kind: "task" as const, task };
  if (!pull) return <PullLink key={task.id} task={task} />;
  const checks = pull.checks;
  const parts = checks && [
    checks.failed > 0 && t("pull.checksFailed", { count: checks.failed, formatted: count(checks.failed) }),
    checks.pending > 0 && t("pull.checksPending", { count: checks.pending, formatted: count(checks.pending) }),
    checks.passed > 0 && t("pull.checksPassed", { count: checks.passed, formatted: count(checks.passed) }),
  ].filter(Boolean);
  return (
    <section aria-label={t("pull.section")} className="flex flex-col gap-1.5 text-sm">
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
        <button type="button" onClick={() => void openExternal(pull.url)} title={pull.url}
          className="focus-visible:outline-primary hover:bg-muted flex min-w-0 items-center gap-1 rounded-md px-1 font-medium focus-visible:outline-2">
          <span className="truncate">{t("pull.number", { repo: `${pull.owner}/${pull.repo}`, number: pull.number })}</span>
          <ExternalLinkIcon aria-hidden className="size-3 shrink-0" />
        </button>
        <span className={cx("text-xs", STATE_TONE[pull.state])}>{t(`pull.state.${pull.state}`)}</span>
      </div>
      {pull.state === "open" && (
        <p className={cx("text-xs", checks?.failed ? "text-failed" : "text-muted-fg")}>
          {parts?.length ? parts.join(" · ") : t(checks ? "pull.noChecks" : "pull.checksUnknown")}
          {pull.checked_at && <span className="text-muted-fg"> · {relative(pull.checked_at, now)}</span>}
        </p>
      )}
      {pull.state === "open" && !!checks?.failing.length && (
        <ul aria-label={t("pull.failingList")} className="flex flex-col gap-0.5 text-xs">
          {checks.failing.map((check) => (
            <li key={`${check.name}:${check.url ?? ""}`} className="min-w-0">
              {check.url
                ? <button type="button" onClick={() => void openExternal(check.url!)} title={check.url}
                    className="text-failed hover:underline focus-visible:outline-primary max-w-full truncate rounded-sm text-start focus-visible:outline-2">{check.name}</button>
                : <span className="text-failed">{check.name}</span>}
            </li>
          ))}
        </ul>
      )}
      {pull.state === "merged" && task.worktree?.state === "active" && <p className="text-muted-fg text-xs">{t("pull.mergedHint")}</p>}
      <div className="flex flex-wrap gap-1">
        <ActionButton id="task.pull.fix" target={target} className={SMALL} />
        <ActionButton id="task.pull.publish" target={target} className={SMALL} />
        <ActionButton id="task.pull.edit" target={target} className={SMALL} />
        <ActionButton id="task.pull.refresh" target={target} className={SMALL} iconOnly />
      </div>
      {pull.state === "closed" && task.worktree?.state === "active" && isSettled(task.status) && <PullLink key={task.id} task={task} />}
    </section>
  );
}

function PullLink({ task }: { task: Task }) {
  const { t } = useTranslation();
  const [manual, setManual] = useState(false);
  const [reference, setReference] = useState("");
  const { candidates, link } = usePullLink(task);
  return (
    <div className="flex flex-col items-start gap-1.5 text-xs">
      {candidates.isFetching ? <p className="text-muted-fg">{t("pull.searching")}</p>
        : candidates.isError ? (
          <div className="text-muted-fg">
            <p>{t("pull.searchError")}</p>
            <button type="button" className="underline" onClick={() => void candidates.refetch()}>{t("pull.retrySearch")}</button>
          </div>
        ) : candidates.data?.length ? (
          candidates.data.map((pull) => (
            <div key={pull.number} className="flex w-full flex-wrap items-center gap-1">
              <button type="button" className="hover:underline" onClick={() => void openExternal(pull.url)} title={pull.branch}>
                {t("pull.number", { repo: `${pull.owner}/${pull.repo}`, number: pull.number })}
                <ExternalLinkIcon aria-hidden className="ms-1 inline size-3" />
              </button>
              <Button className={SMALL} disabled={link.isPending} onClick={() => link.mutate(pull.url)}>
                {t("pull.linkNumber", { number: pull.number })}
              </Button>
            </div>
          ))
        ) : !task.pull && !manual && (
          <>
            <ActionButton id="task.pull.publish" target={{ kind: "task", task }} className={SMALL} />
            <p className="text-muted-fg">{t("pull.openHint")}</p>
          </>
        )}
      <button type="button" className="text-muted-fg hover:underline" aria-expanded={manual}
        onClick={() => { link.reset(); setManual(!manual); }} disabled={link.isPending}>
        {t("pull.manual")}
      </button>
      {manual && (
        <form className="flex w-full flex-col items-start gap-1" onSubmit={(event) => {
          event.preventDefault();
          if (reference.trim() && !link.isPending) link.mutate(reference.trim());
        }}>
          <input className="border-input w-full rounded-md border bg-transparent px-2 py-1" aria-label={t("pull.reference")}
            placeholder={t("pull.reference")} value={reference} onChange={(e) => setReference(e.target.value)} />
          <p className="text-muted-fg">{t("pull.linkHint")}</p>
          <Button type="submit" className={SMALL} disabled={!reference.trim() || link.isPending}>{t("pull.link")}</Button>
        </form>
      )}
      {link.error && <p role="alert" className="text-failed break-words">{link.error.message}</p>}
    </div>
  );
}
