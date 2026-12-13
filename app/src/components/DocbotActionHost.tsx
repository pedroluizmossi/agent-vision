import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { ApiError } from "@/api";
import { useTargetHandler } from "@/lib/action-host";
import { invalidateActions } from "@/lib/actions";
import { docRequestOf, gapOf, type GapTarget } from "@/lib/actions/docbot";
import { useAnalyzeBotRequest, useGapAction, useMarkBotRequestReleased } from "@/lib/daemon";
import { DOC_REQUEST_KEY, GAP_ACTION_KEY, type GapAction } from "@/lib/daemon/bots";
import { usePendingVariables } from "@/lib/mutation-state";

const idOf = (variables: unknown) =>
  typeof variables === "string" ? variables : (variables as { id?: string } | undefined)?.id;

/** Quem executa as ações do bot de documentação (`lib/actions/docbot.ts`), montado uma vez no shell. */
export function DocbotActionHost() {
  const analyze = useAnalyzeBotRequest();
  const released = useMarkBotRequestReleased();
  const action = useGapAction();
  // Um pedido por lacuna de cada vez, também o retorno (útil, falso) que o cartão manda.
  const gapsBusy = usePendingVariables(GAP_ACTION_KEY).map(idOf);
  const analyzing = usePendingVariables([...DOC_REQUEST_KEY, "analyze"]).map(idOf);
  const releasing = usePendingVariables([...DOC_REQUEST_KEY, "released"]).map(idOf);
  const busyKey = [...gapsBusy, "|", ...analyzing, "|", ...releasing].join(",");
  useEffect(() => { invalidateActions(); }, [busyKey]);
  const [publishing, setPublishing] = useState<GapTarget>();
  const [warning, setWarning] = useState<{ target: GapTarget; message: string }>();
  const [ignoring, setIgnoring] = useState<GapTarget>();
  // A recusa fica no cartão e no parecer (`useLastError`); aqui só se trata o aviso da política.
  const quiet = () => undefined;
  const publish = (target: GapTarget, confirm?: boolean) =>
    action.mutateAsync({ kind: "publish", id: target.gap.id, confirm }).catch((e: unknown) => {
      if (!confirm && e instanceof ApiError && e.code === "publish_warn") setWarning({ target, message: e.message });
    });

  useTargetHandler("docRequest.reanalyze", docRequestOf, ({ request }) =>
    analyze.mutateAsync({ id: request.id, force: true }).catch(quiet), ({ request }) => !analyzing.includes(request.id));
  useTargetHandler("docRequest.markReleased", docRequestOf, ({ request }) =>
    released.mutateAsync(request.id).catch(quiet), ({ request }) => !releasing.includes(request.id));
  const free = ({ gap }: GapTarget) => !gapsBusy.includes(gap.id);
  useTargetHandler("gap.prepare", gapOf, ({ gap }) => action.mutateAsync({ kind: "prepare", id: gap.id }).catch(quiet), free);
  useTargetHandler("gap.publish", gapOf, setPublishing, free);
  useTargetHandler("gap.ignore", gapOf, setIgnoring, free);

  return <>
    {publishing && (
      <PublishConfirm key={publishing.gap.id} target={publishing} warning={false}
        close={(confirmed) => { setPublishing(undefined); if (confirmed) void publish(publishing); }} />
    )}
    {warning && (
      <PublishConfirm key={warning.target.gap.id} target={warning.target} warning={warning.message}
        close={(confirmed) => { setWarning(undefined); if (confirmed) void publish(warning.target, true); }} />
    )}
    {ignoring && <IgnoreGap key={ignoring.gap.id} target={ignoring} run={action.mutateAsync} close={() => setIgnoring(undefined)} />}
  </>;
}

/**
 * Publicar confirma antes, com os arquivos que a edição mudou (o que vai para o PR do destino) e a nota; com a
 * política pedindo cuidado (`warning`), mostra o motivo do daemon e pede confirmação de novo.
 */
function PublishConfirm({ target: { gap, targetName }, warning, close }: {
  target: GapTarget; warning: string | false; close: (confirmed: boolean) => void;
}) {
  const { t } = useTranslation();
  const files = gap.files ?? [];
  const confirm = t(warning === false ? "docbot.gap.publish" : "docbot.gap.publishAnyway");
  return (
    <AlertDialog open onOpenChange={(open, details) => { if (!open) close(details.returnValue === "confirm"); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle>{t(warning === false ? "docbot.gap.publishTitle" : "docbot.gap.publishWarnTitle")}</AlertDialogTitle>
        <AlertDialogDescription>{warning === false ? t("docbot.gap.publishDescription", { target: targetName }) : warning}</AlertDialogDescription>
        {files.length === 0 ? <p className="text-muted-fg text-sm">{t("docbot.gap.filesUnknown")}</p> : (
          <section aria-label={t("docbot.gap.files")} className="border-line max-h-48 overflow-y-auto rounded-lg border p-2">
            <FileList files={files} />
          </section>
        )}
        {warning === false && gap.note && <p className="text-muted-fg text-sm whitespace-pre-wrap break-words">{gap.note}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="bg-primary text-primary-fg border-primary" data-agent-confirm={confirm}>
            {confirm}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function IgnoreGap({ target: { gap }, run, close }: {
  target: GapTarget; run: (action: GapAction) => Promise<unknown>; close: () => void;
}) {
  const { t } = useTranslation();
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const confirm = async () => {
    setError(null);
    setPending(true);
    try {
      await run({ kind: "ignore", id: gap.id, reason: reason.trim() });
      close();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("docbot.gap.actionError"));
    } finally {
      setPending(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => { if (!open) close(); }}>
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
          <Button onClick={() => void confirm()} disabled={!reason.trim() || pending} className="bg-primary text-primary-fg border-primary">
            {t("docbot.gap.ignoreConfirm")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** Os arquivos que a edição mudou no destino, um por linha (o cartão da lacuna usa também). */
export function FileList({ files }: { files: readonly string[] }) {
  return (
    <ul className="flex flex-col gap-0.5">
      {files.map((file) => <li key={file}><code className="font-mono text-xs break-all">{file}</code></li>)}
    </ul>
  );
}
