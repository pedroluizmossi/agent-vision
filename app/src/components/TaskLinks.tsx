// Os pull requests e as issues ligados à conversa (ADR 0069): o daemon os acha e consulta; aqui só se mostra,
// tira e liga. O PR da worktree tem o cartão dele (`TaskPullCard`) e não se repete.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CircleDotIcon, GitPullRequestIcon, LinkIcon, PlusIcon, RefreshCwIcon, XIcon } from "lucide-react";
import type { TFunction } from "i18next";
import type { ConversationLink, Task } from "@/api";
import { cx } from "@/lib/cx";
import { useTaskLinks } from "@/lib/daemon";
import { count } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { linkUrl, useProviders } from "@/lib/providers";
import { DetailGroup } from "./DetailGroup";

const STATE_TONE = { open: "text-running", merged: "text-completed", closed: "text-muted-fg" } as const;
const ICON = "text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none";

/** Quantos checks com falha a linha mostra; o resto vira um número. */
const MAX_FAILING = 3;

/** O estado e, num PR aberto, o que falta para mesclar: primeiro o que trava. O que o provedor não disse fica de fora. */
function linkFacts({ kind, state, checks, standing }: ConversationLink, t: TFunction): { text: string; tone?: string }[] {
  if (!state) return [{ text: t("taskLinks.unknown") }];
  if (kind === "issue") return [{ text: t(`taskLinks.issueState.${state}`), tone: STATE_TONE[state] }];
  if (state !== "open") return [{ text: t(`pull.state.${state}`), tone: STATE_TONE[state] }];
  const facts: { text: string; tone?: string }[] = [
    standing?.draft ? { text: t("taskLinks.draft") }
      : standing?.merge === "ready" ? { text: t("taskLinks.ready"), tone: "text-completed" }
        : { text: t("pull.state.open"), tone: STATE_TONE.open },
  ];
  if (standing?.merge === "conflict") facts.push({ text: t("taskLinks.conflict"), tone: "text-failed" });
  if (checks?.failed) facts.push({ text: t("taskLinks.ci.failed"), tone: "text-failed" });
  else if (checks?.pending) facts.push({ text: t("taskLinks.ci.pending") });
  else if (checks?.passed) facts.push({ text: t("taskLinks.ci.passed") });
  if (standing?.review) facts.push({ text: t(`taskLinks.review.${standing.review}`), tone: standing.review === "changes_requested" ? "text-failed" : undefined });
  return facts;
}

export function TaskLinks({ task }: { task: Task }) {
  const { t } = useTranslation();
  const { add, remove, refresh } = useTaskLinks(task.id);
  useProviders();
  const [adding, setAdding] = useState(false);
  const [url, setUrl] = useState("");
  const { pull } = task;
  const links = (task.links ?? []).filter((link) => !link.hidden
    && !(pull && pull.number === link.number && `${pull.host}/${pull.owner}/${pull.repo}`.toLowerCase() === `${link.host}/${link.owner}/${link.repo}`.toLowerCase()));
  if (links.length === 0) return null;
  const onError = (error: Error) => void toast.error(t("taskLinks.error"), { description: error.message });
  const busy = add.isPending || remove.isPending || refresh.isPending;
  return (
    <DetailGroup id="links" label={t("taskLinks.title")} icon={LinkIcon} summary={count(links.length)}>
      <ul aria-label={t("taskLinks.title")} className="flex flex-col gap-2 text-sm">
        {links.map((link) => {
          const name = `${link.owner}/${link.repo}#${link.number}`;
          const Icon = link.kind === "pull" ? GitPullRequestIcon : CircleDotIcon;
          // Sem o plugin que conhece o endereço, o vínculo só pode ser tirado.
          const href = linkUrl(link);
          const origin = t(`taskLinks.origin.${link.kind}.${link.origin}`, { number: link.closed_by });
          const facts = linkFacts(link, t);
          const failing = link.state === "open" ? link.checks?.failing ?? [] : [];
          const more = (link.checks?.failed ?? 0) - Math.min(failing.length, MAX_FAILING);
          return (
            <li key={`${link.kind} ${link.host}/${name}`.toLowerCase()} className="flex min-w-0 items-start gap-2">
              <Icon aria-hidden className={cx("mt-0.5 size-3.5 shrink-0", facts[0]!.tone ?? "text-muted-fg")} />
              <div className="min-w-0 flex-1">
                <button type="button" disabled={!href} onClick={() => void openExternal(href)} title={[name, link.title, origin].filter(Boolean).join(" · ")}
                  className="focus-visible:outline-primary line-clamp-2 max-w-full rounded-sm text-start font-medium wrap-anywhere enabled:hover:underline focus-visible:outline-2">
                  <span className="sr-only">{t(`taskLinks.kind.${link.kind}`)} </span>
                  #{link.number} {link.title ?? `${link.owner}/${link.repo}`}
                </button>
                <p className="text-muted-fg text-xs">
                  {facts.map(({ text, tone }, at) => (
                    <span key={text}><span className={cx("inline-block", tone)}>{text}</span>{(!link.size || at < facts.length - 1) && " · "}</span>
                  ))}
                  {link.size && <br />}
                  <span title={`${link.owner}/${link.repo}`}>{link.repo}</span>
                  {link.size && (
                    <> · <span className="inline-block tabular-nums">
                      <span className="text-completed">+{count(link.size.additions)}</span> <span className="text-failed">−{count(link.size.deletions)}</span>
                      {" "}{t("taskLinks.files", { count: link.size.files, formatted: count(link.size.files) })}
                    </span></>
                  )}
                  {link.origin === "closes" && <> · {origin}</>}
                </p>
                {failing.length > 0 && (
                  <ul aria-label={t("pull.failingList")} className="mt-0.5 flex flex-col gap-0.5 text-xs">
                    {failing.slice(0, MAX_FAILING).map((check) => (
                      <li key={`${check.name}:${check.url ?? ""}`} className="flex min-w-0">
                        {check.url
                          ? <button type="button" onClick={() => void openExternal(check.url!)} title={check.name}
                              className="text-failed focus-visible:outline-primary max-w-full truncate rounded-sm text-start hover:underline focus-visible:outline-2">{check.name}</button>
                          : <span title={check.name} className="text-failed truncate">{check.name}</span>}
                      </li>
                    ))}
                    {more > 0 && <li className="text-muted-fg">{t("taskLinks.moreFailing", { count: more, formatted: count(more) })}</li>}
                  </ul>
                )}
              </div>
              <Button aria-label={t("taskLinks.remove", { name })} title={t("taskLinks.remove", { name })} className={ICON} disabled={busy}
                onClick={() => remove.mutate(link, { onError })}>
                <XIcon aria-hidden className="size-3.5" />
              </Button>
            </li>
          );
        })}
      </ul>
      {adding && (
        <form className="flex gap-1" onSubmit={(event) => {
          event.preventDefault();
          if (url.trim() && !busy) add.mutate(url.trim(), { onError, onSuccess: () => { setUrl(""); setAdding(false); } });
        }}>
          <input autoFocus aria-label={t("taskLinks.url")} placeholder="https://…" value={url} onChange={(e) => setUrl(e.target.value)}
            className="border-input min-w-0 flex-1 rounded-md border bg-transparent px-2 py-1 text-xs" />
          <Button type="submit" className="h-7 px-2 text-xs" disabled={!url.trim() || busy}>{t("taskLinks.save")}</Button>
        </form>
      )}
      <div className="flex items-center gap-1">
        <Button className="h-7 px-2 text-xs" aria-expanded={adding} onClick={() => setAdding(!adding)}>
          <PlusIcon aria-hidden className="size-3.5" /> {t("taskLinks.add")}
        </Button>
        <Button aria-label={t("taskLinks.refresh")} title={t("taskLinks.refresh")} className={ICON} disabled={busy}
          onClick={() => refresh.mutate(undefined, { onError })}>
          <RefreshCwIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
    </DetailGroup>
  );
}
