// O pull request de uma tarefa isolada no painel de detalhes (ADR 0038): abrir, o estado dele e do CI, levar as
// falhas ao agent e atualizar depois da correção. As regras de quando cada coisa vale são das ações
// (`lib/actions/tasks.ts`); o vínculo fica no daemon, em `task.pull`.
import { useTranslation } from "react-i18next";
import { ExternalLinkIcon, GitPullRequestIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { usePullLink } from "@/lib/daemon";
import { canPublish } from "@/lib/actions/tasks";
import { cx } from "@/lib/cx";
import { useNow } from "@/hooks/use-now";
import { relative } from "@/lib/format";
import { worktreeDelivery } from "@/lib/worktree-delivery";
import { openExternal } from "@/lib/links";
import { ActionButton } from "./ActionButton";
import { FailingChecks, PullLine, pullFacts } from "./PullSummary";
import { PlainButton } from "@/components/PlainButton";

const SMALL = "h-7 px-2 text-xs";

export function TaskPullCard({ task }: { task: Task }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const pull = task.pull;
  if (!pull && !canPublish(task)) return null;
  const target = { kind: "task" as const, task };
  if (!pull) return <PullLink key={task.id} task={task} />;
  const facts = pullFacts(pull, t);
  // Aqui o PR é o trabalho da tarefa: a falta de CI também se diz.
  const { passed = 0, failed = 0, pending = 0 } = pull.checks ?? {};
  if (pull.state === "open" && passed + failed + pending === 0) facts.push({ text: t(pull.checks ? "pull.noChecks" : "pull.checksUnknown") });
  return (
    <section aria-label={t("pull.section")} className="flex flex-col gap-1.5 text-sm">
      <div className="flex min-w-0 items-start gap-2">
        <GitPullRequestIcon aria-hidden className={cx("mt-0.5 size-3.5 shrink-0", facts[0].tone ?? "text-muted-fg")} />
        <div className="min-w-0 flex-1">
          <PlainButton onClick={() => void openExternal(pull.url)} title={[`${pull.owner}/${pull.repo}#${pull.number}`, pull.title].filter(Boolean).join(" · ")}
            className="focus-visible:outline-primary line-clamp-2 max-w-full rounded-sm text-start font-medium wrap-anywhere hover:underline focus-visible:outline-2">
            #{pull.number} {pull.title ?? `${pull.owner}/${pull.repo}`}
          </PlainButton>
          <PullLine facts={facts} owner={pull.owner} repo={pull.repo} size={pull.size}>
            {pull.state === "open" && pull.checked_at && <> · {t("pull.checkedAt", { when: relative(pull.checked_at, now) })}</>}
          </PullLine>
          <FailingChecks state={pull.state} checks={pull.checks} />
        </div>
      </div>
      {/* A linha da worktree, nos mesmos detalhes, já diz se ela se encerra ou o que sobrou. */}
      {pull.state === "merged" && task.worktree?.state === "active" && !worktreeDelivery(task.worktree, t)
        && <p className="text-muted-fg text-xs">{t(pull.linked ? "pull.mergedLinkedHint" : "pull.mergedHint")}</p>}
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
            <PlainButton className="underline" onClick={() => void candidates.refetch()}>{t("pull.retrySearch")}</PlainButton>
          </div>
        ) : candidates.data?.length ? (
          candidates.data.map((pull) => (
            <div key={pull.number} className="flex w-full flex-wrap items-center gap-1">
              <PlainButton className="hover:underline" onClick={() => void openExternal(pull.url)} title={pull.branch}>
                {t("pull.number", { repo: `${pull.owner}/${pull.repo}`, number: pull.number })}
                <ExternalLinkIcon aria-hidden className="ms-1 inline size-3" />
              </PlainButton>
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
      <PlainButton className="text-muted-fg hover:underline" aria-expanded={manual}
        onClick={() => { link.reset(); setManual(!manual); }} disabled={link.isPending}>
        {t("pull.manual")}
      </PlainButton>
      {manual && (
        <form className="flex w-full flex-col items-start gap-1" onSubmit={(event) => {
          event.preventDefault();
          if (reference.trim() && !link.isPending) link.mutate(reference.trim());
        }}>
          <Input className="h-7 w-full px-2 text-xs" aria-label={t("pull.reference")}
            placeholder={t("pull.reference")} value={reference} onChange={(e) => setReference(e.target.value)} />
          <p className="text-muted-fg">{t("pull.linkHint")}</p>
          <Button type="submit" className={SMALL} disabled={!reference.trim() || link.isPending}>{t("pull.link")}</Button>
        </form>
      )}
      {link.error && <p role="alert" className="text-failed break-words">{link.error.message}</p>}
    </div>
  );
}
