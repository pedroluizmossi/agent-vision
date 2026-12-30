// O que se vê de um pull request, igual onde quer que ele apareça: na lista de PRs da conversa (`TaskLinks`) e no cartão do
// PR da worktree (`TaskPullCard`). O que o provedor não disse fica de fora.
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import type { TaskPull } from "@/api";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { PlainButton } from "@/components/PlainButton";

export const STATE_TONE = { open: "text-running", merged: "text-completed", closed: "text-muted-fg" } as const;

/** Quantos checks com falha aparecem; o resto vira um número. */
const MAX_FAILING = 3;

export interface Fact {
  text: string;
  tone?: string;
}

type Pull = Pick<TaskPull, "checks" | "standing" | "size" | "repo" | "owner"> & { state: NonNullable<TaskPull["state"]> };

/** O CI do último commit do PR; nada, se o provedor não falou dele ou não há checks. */
function ciFact(checks: Pull["checks"], t: TFunction): Fact[] {
  if (checks?.failed) return [{ text: t("taskLinks.ci.failed"), tone: "text-failed" }];
  if (checks?.pending) return [{ text: t("taskLinks.ci.pending") }];
  return checks?.passed ? [{ text: t("taskLinks.ci.passed") }] : [];
}

/** O estado e, num PR aberto, o que falta para mesclar: primeiro o que trava. No mesclado, se ele entrou com o CI passando. */
export function pullFacts({ state, checks, standing }: Pick<Pull, "state" | "checks" | "standing">, t: TFunction): [Fact, ...Fact[]] {
  if (state !== "open") {
    return [{ text: t(`pull.state.${state}`), tone: STATE_TONE[state] }, ...(state === "merged" ? ciFact(checks, t) : [])];
  }
  const facts: [Fact, ...Fact[]] = [
    standing?.draft ? { text: t("taskLinks.draft") }
      : standing?.merge === "ready" ? { text: t("taskLinks.ready"), tone: "text-completed" }
        : { text: t("pull.state.open"), tone: STATE_TONE.open },
  ];
  if (standing?.merge === "conflict") facts.push({ text: t("taskLinks.conflict"), tone: "text-failed" });
  facts.push(...ciFact(checks, t));
  if (standing?.review) facts.push({ text: t(`taskLinks.review.${standing.review}`), tone: standing.review === "changes_requested" ? "text-failed" : undefined });
  return facts;
}

/** A linha de fatos; com o tamanho, o repositório e ele vão para uma segunda. `children` fecha a última. */
export function PullLine({ facts, owner, repo, size, children }: { facts: readonly Fact[]; children?: ReactNode } & Pick<Pull, "owner" | "repo" | "size">) {
  const { t } = useTranslation();
  return (
    <p className="text-muted-fg text-xs">
      {facts.map(({ text, tone }, at) => (
        <span key={text}><span className={cx("inline-block", tone)}>{text}</span>{(!size || at < facts.length - 1) && " · "}</span>
      ))}
      {size && <br />}
      <span title={`${owner}/${repo}`}>{repo}</span>
      {size && (
        <> · <span className="inline-block tabular-nums">
          <span className="text-completed">+{count(size.additions)}</span> <span className="text-failed">−{count(size.deletions)}</span>
          {" "}{t("taskLinks.files", { count: size.files, formatted: count(size.files) })}
        </span></>
      )}
      {children}
    </p>
  );
}

/** Os checks que falharam num PR aberto ou mesclado, cada um com o seu link. */
export function FailingChecks({ state, checks }: { state?: Pull["state"]; checks: Pull["checks"] }) {
  const { t } = useTranslation();
  const failing = state === "open" || state === "merged" ? checks?.failing ?? [] : [];
  if (failing.length === 0) return null;
  const more = (checks?.failed ?? 0) - Math.min(failing.length, MAX_FAILING);
  return (
    <ul aria-label={t("pull.failingList")} className="mt-0.5 flex flex-col gap-0.5 text-xs">
      {failing.slice(0, MAX_FAILING).map((check) => (
        <li key={`${check.name}:${check.url ?? ""}`} className="flex min-w-0">
          {check.url
            ? <PlainButton onClick={() => void openExternal(check.url!)} title={check.name}
                className="text-failed focus-visible:outline-primary max-w-full truncate rounded-sm text-start hover:underline focus-visible:outline-2">{check.name}</PlainButton>
            : <span title={check.name} className="text-failed truncate">{check.name}</span>}
        </li>
      ))}
      {more > 0 && <li className="text-muted-fg">{t("taskLinks.moreFailing", { count: more, formatted: count(more) })}</li>}
    </ul>
  );
}
