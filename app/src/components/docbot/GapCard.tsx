import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ThumbsDownIcon, ThumbsUpIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { ApiError, type Gap } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { FileList } from "@/components/DocbotActionHost";
import { GapStateBadge } from "@/components/docbot/DocbotBadges";
import { useGapAction } from "@/lib/daemon";
import { GAP_ACTION_KEY } from "@/lib/daemon/bots";
import { citationLabel, shortSha } from "@/lib/docbot";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { useLastMutation } from "@/lib/mutation-state";

const PRIMARY = "bg-primary text-primary-fg border-primary";

/**
 * Uma lacuna do parecer: onde está a promessa (citação conferida no destino), por que ficou errada, a
 * proposta e o que dá para fazer com ela agora. Preparar, publicar e ignorar são ações da lacuna
 * (`lib/actions/docbot.ts`), com as confirmações no `DocbotActionHost`; o retorno (útil, falso) fica aqui. A
 * recusa do daemon aparece no cartão, lida do cache de mutações. Se a edição mudou depois de pronta, o daemon
 * recusa e grava a lista nova, que a tela relê.
 */
export function GapCard({ gap, targetName }: { gap: Gap; targetName: string }) {
  const { t } = useTranslation();
  // Daemon mais antigo que o app não manda `files`: sem a lista, o cartão continua de pé.
  const files = gap.files ?? [];
  const feedback = useGapAction();
  // O último pedido sobre esta lacuna, daqui ou do host: em andamento desliga o retorno; a recusa aparece embaixo.
  const last = useLastMutation(GAP_ACTION_KEY, (variables) => (variables as { id?: string } | undefined)?.id === gap.id);
  const busy = last?.status === "pending";
  // O aviso da política não é recusa: o host pede a confirmação de novo.
  const failure = last?.status === "error" && !(last.error instanceof ApiError && last.error.code === "publish_warn")
    ? last.error instanceof Error && last.error.message ? last.error.message : t("docbot.gap.actionError") : null;
  const published = externalHttpsUrl(gap.published?.url ?? null);
  const target = { kind: "gap" as const, gap, targetName };

  const title = `${targetName} · ${gap.subject}`;
  return (
    <li aria-label={title} className="border-line flex flex-col gap-2 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm font-medium">{targetName}</span>
        {gap.link.role && <span className="text-muted-fg text-xs">{gap.link.role}</span>}
        <GapStateBadge state={gap.state} />
        {gap.derived && (
          <span title={t("docbot.gap.derivedHint")} className="border-line text-muted-fg rounded-pill border px-2 text-xs leading-5">
            {t("docbot.gap.derived")}
          </span>
        )}
        <span className="text-muted-fg ml-auto text-xs tabular-nums" title={t("docbot.gap.lastSeenHint")}>
          {t("docbot.gap.lastSeen", { sha: shortSha(gap.last_sha) })}
        </span>
      </div>
      <p className="text-sm font-medium">{gap.subject}</p>
      <figure className="flex flex-col gap-1">
        <figcaption className="text-muted-fg font-mono text-xs break-all">
          {citationLabel({ path: gap.path, start_line: gap.start_line, end_line: gap.end_line, sha: gap.target_sha })}
        </figcaption>
        <blockquote className="border-line bg-muted border-l-2 px-2 py-1 font-mono text-xs whitespace-pre-wrap break-words">{gap.quote}</blockquote>
      </figure>
      <dl className="grid gap-1 text-sm sm:grid-cols-[auto_1fr] sm:gap-x-3">
        <dt className="text-muted-fg text-xs">{t("docbot.gap.why")}</dt>
        <dd className="whitespace-pre-wrap break-words">{gap.why}</dd>
        {gap.proposal && (
          <>
            <dt className="text-muted-fg text-xs">{t("docbot.gap.proposal")}</dt>
            <dd className="whitespace-pre-wrap break-words">{gap.proposal}</dd>
          </>
        )}
        {files.length > 0 && (
          <>
            <dt className="text-muted-fg text-xs">{t("docbot.gap.files")}</dt>
            <dd><FileList files={files} /></dd>
          </>
        )}
        {gap.note && (
          <>
            <dt className="text-muted-fg text-xs">{t("docbot.gap.note")}</dt>
            <dd className="text-muted-fg whitespace-pre-wrap break-words">{gap.note}</dd>
          </>
        )}
      </dl>
      {gap.link.edit === "off" && gap.state === "open" && <p className="text-muted-fg text-xs">{t("docbot.gap.editOff")}</p>}

      <div className="flex flex-wrap items-center gap-2">
        <ActionButton id="gap.prepare" target={target} className={PRIMARY} />
        <ActionButton id="gap.publish" target={target} className={PRIMARY} />
        {gap.task_id && (
          <Button render={<Link to="/tasks/$taskId" params={{ taskId: gap.task_id }} />} className="no-underline">
            {t("docbot.gap.openTask")}
          </Button>
        )}
        {published && gap.published && (
          <a href={published.href} className="hover:text-primary text-sm no-underline hover:underline"
            onClick={(e) => { e.preventDefault(); void openExternal(published.href); }}>
            {t("docbot.gap.publishedPull", { number: gap.published.number, state: t(`docbot.publishedState.${gap.published.state}`) })}
          </a>
        )}
        <ActionButton id="gap.ignore" target={target} />
        <span className="ml-auto flex items-center gap-1" role="group" aria-label={t("docbot.gap.feedback")}>
          <span aria-hidden className="text-muted-fg me-1 text-xs">{t("docbot.gap.feedback")}</span>
          <FeedbackButton
            label={t("docbot.gap.useful")}
            pressed={gap.feedback === true}
            disabled={busy}
            onClick={() => feedback.mutate({ kind: "feedback", id: gap.id, useful: true })}
            icon={<ThumbsUpIcon aria-hidden className="size-3.5" />}
          />
          <FeedbackButton
            label={t("docbot.gap.false")}
            pressed={gap.feedback === false}
            disabled={busy}
            onClick={() => feedback.mutate({ kind: "feedback", id: gap.id, useful: false })}
            icon={<ThumbsDownIcon aria-hidden className="size-3.5" />}
          />
        </span>
      </div>
      {failure && <p role="alert" className="text-failed text-sm break-words">{failure}</p>}
    </li>
  );
}

function FeedbackButton({ label, pressed, disabled, onClick, icon }: {
  label: string;
  pressed: boolean;
  disabled: boolean;
  onClick: () => void;
  icon: ReactNode;
}) {
  return (
    <Button
      aria-pressed={pressed}
      onClick={onClick} disabled={disabled}
      className="text-muted-fg aria-pressed:bg-muted aria-pressed:text-fg h-auto gap-1 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
    >
      {icon} <span>{label}</span>
    </Button>
  );
}
