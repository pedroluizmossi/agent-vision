import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { EyeOffIcon, FilePenLineIcon, GitPullRequestArrowIcon, ThumbsDownIcon, ThumbsUpIcon } from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { ApiError, type Gap } from "@/api";
import { GapStateBadge } from "@/components/docbot/DocbotBadges";
import { useGapAction, type GapAction } from "@/lib/daemon";
import { canIgnore, canPrepare, canPublish, citationLabel, shortSha } from "@/lib/docbot";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { defineControl } from "@/lib/control-actions";

const prepareAction = defineControl("gapCard.prepare", "docbot.gap.prepare");
const publishAction = defineControl("gapCard.publish", "docbot.gap.publish");
const ignoreAction = defineControl("gapCard.ignore", "docbot.gap.ignore");
const ignoreConfirmAction = defineControl("gapCard.ignoreConfirm", "docbot.gap.ignoreConfirm");
const feedbackAction = defineControl("gapCard.feedback", "contextMenu.actions");


/**
 * Uma lacuna do parecer: onde está a promessa (citação conferida no destino), por que ficou errada, a
 * proposta e o que dá para fazer com ela agora. Publicar sempre confirma antes, com os arquivos que a edição
 * mudou (`gap.files`, o que vai para o PR do destino) e a nota da lacuna; com a política pedindo cuidado, mostra
 * também o motivo do daemon e pede confirmação de novo. Se a edição mudou depois de pronta, o daemon recusa e
 * grava a lista nova, que a tela relê.
 */
export function GapCard({ gap, targetName }: { gap: Gap; targetName: string }) {
  const { t } = useTranslation();
  // Daemon mais antigo que o app não manda `files`: sem a lista, o cartão continua de pé.
  const files = gap.files ?? [];
  const action = useGapAction();
  const [ignoring, setIgnoring] = useState(false);
  const [reason, setReason] = useState("");
  const [confirming, setConfirming] = useState(false);
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const published = externalHttpsUrl(gap.published?.url ?? null);

  const run = async (next: GapAction) => {
    setError(null);
    try {
      await action.mutateAsync(next);
      return true;
    } catch (e) {
      if (next.kind === "publish" && e instanceof ApiError && e.code === "publish_warn") setWarning(e.message);
      else setError(e instanceof Error ? e.message : t("docbot.gap.actionError"));
      return false;
    }
  };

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
        {canPrepare(gap.state, gap.link.edit) && (
          <Button {...prepareAction.button(() => void run({ kind: "prepare", id: gap.id }), { disabled: action.isPending })} className="bg-primary text-primary-fg border-primary">
            <FilePenLineIcon aria-hidden className="size-4" /> <span>{t("docbot.gap.prepare")}</span>
          </Button>
        )}
        {canPublish(gap.state) && (
          <Button {...publishAction.button(() => setConfirming(true), { disabled: action.isPending })} className="bg-primary text-primary-fg border-primary">
            <GitPullRequestArrowIcon aria-hidden className="size-4" /> <span>{t("docbot.gap.publish")}</span>
          </Button>
        )}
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
        {canIgnore(gap.state) && (
          <Button {...ignoreAction.button(() => { setReason(""); setIgnoring(true); }, { disabled: action.isPending })}>
            <EyeOffIcon aria-hidden className="size-4" /> <span>{t("docbot.gap.ignore")}</span>
          </Button>
        )}
        <span className="ml-auto flex items-center gap-1" role="group" aria-label={t("docbot.gap.feedback")}>
          <span aria-hidden className="text-muted-fg me-1 text-xs">{t("docbot.gap.feedback")}</span>
          <FeedbackButton
            label={t("docbot.gap.useful")}
            pressed={gap.feedback === true}
            disabled={action.isPending}
            onClick={() => void run({ kind: "feedback", id: gap.id, useful: true })}
            icon={<ThumbsUpIcon aria-hidden className="size-3.5" />}
          />
          <FeedbackButton
            label={t("docbot.gap.false")}
            pressed={gap.feedback === false}
            disabled={action.isPending}
            onClick={() => void run({ kind: "feedback", id: gap.id, useful: false })}
            icon={<ThumbsDownIcon aria-hidden className="size-3.5" />}
          />
        </span>
      </div>
      {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}

      <Dialog open={ignoring} onOpenChange={setIgnoring}>
        <DialogBackdrop />
        <DialogContent className="modal-sm gap-4">
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">{t("docbot.gap.ignoreTitle")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("docbot.gap.ignoreDescription", { path: gap.path })}</DialogDescription>
            {gap.state === "published" && gap.published?.state === "open" && (
              <p className="text-cancelled text-sm">{t("docbot.gap.ignorePublished", { number: gap.published.number })}</p>
            )}
          </div>
          <Field>
            <FieldLabel>{t("docbot.gap.ignoreReason")}</FieldLabel>
            <Textarea rows={3} value={reason} onChange={(e) => setReason(e.currentTarget.value)} />
          </Field>
          {/* A recusa aparece aqui: o aviso do cartão fica atrás do fundo do diálogo, e o botão pareceria não fazer nada. */}
          {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("docbot.cancel")}</DialogClose>
            <Button
              {...ignoreConfirmAction.button(() => void run({ kind: "ignore", id: gap.id, reason: reason.trim() }).then((ok) => ok && setIgnoring(false)), { disabled: !reason.trim() || action.isPending })}
              className="bg-primary text-primary-fg border-primary"
            >
              {t("docbot.gap.ignoreConfirm")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      <AlertDialog open={confirming} onOpenChange={(open, details) => {
        if (open) return;
        setConfirming(false);
        if (details.returnValue === "confirm") void run({ kind: "publish", id: gap.id });
      }}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle>{t("docbot.gap.publishTitle")}</AlertDialogTitle>
          <AlertDialogDescription>{t("docbot.gap.publishDescription", { target: targetName })}</AlertDialogDescription>
          <PublishFiles files={files} />
          {gap.note && <p className="text-muted-fg text-sm whitespace-pre-wrap break-words">{gap.note}</p>}
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" className="bg-primary text-primary-fg border-primary" data-agent-confirm={t("docbot.gap.publish")}>
              {t("docbot.gap.publish")}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog open={warning !== null} onOpenChange={(open, details) => {
        if (open) return;
        setWarning(null);
        if (details.returnValue === "confirm") void run({ kind: "publish", id: gap.id, confirm: true });
      }}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle>{t("docbot.gap.publishWarnTitle")}</AlertDialogTitle>
          <AlertDialogDescription>{warning}</AlertDialogDescription>
          <PublishFiles files={files} />
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" className="bg-primary text-primary-fg border-primary" data-agent-confirm={t("docbot.gap.publishAnyway")}>
              {t("docbot.gap.publishAnyway")}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </li>
  );
}

/** Os arquivos que a edição mudou no destino, um por linha. */
function FileList({ files }: { files: readonly string[] }) {
  return (
    <ul className="flex flex-col gap-0.5">
      {files.map((file) => <li key={file}><code className="font-mono text-xs break-all">{file}</code></li>)}
    </ul>
  );
}

/** O que vai para o PR do destino, na confirmação de publicar. */
function PublishFiles({ files }: { files: readonly string[] }) {
  const { t } = useTranslation();
  if (files.length === 0) return <p className="text-muted-fg text-sm">{t("docbot.gap.filesUnknown")}</p>;
  return (
    <section aria-label={t("docbot.gap.files")} className="border-line max-h-48 overflow-y-auto rounded-lg border p-2">
      <FileList files={files} />
    </section>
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
      {...feedbackAction.button(onClick, { disabled: disabled })}
      className="text-muted-fg aria-pressed:bg-muted aria-pressed:text-fg h-auto gap-1 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
    >
      {icon} <span>{label}</span>
    </Button>
  );
}
