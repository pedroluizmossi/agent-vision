import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DownloadIcon, GitBranchIcon, GitMergeIcon, SendIcon, Trash2Icon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { api, isIdle, isSettled, type FileDiff, type Task, type TaskWorktree } from "@/api";
import { saveBlob } from "@/lib/image-actions";
import { canResume } from "@/lib/bulk";
import { refreshTaskCommands } from "@/lib/command-results";
import { isStartUnknown, keys, useDiscardWorktree, useMergeWorktree, useTaskReview } from "@/lib/daemon";
import { taskDraftScope, useDraftState } from "@/lib/drafts";
import { FilePatch, type PatchComments } from "./FilePatch";
import { reviewMessage, type ReviewComment } from "@/lib/review-comments";
import { ReviewChecks } from "@/components/ReviewChecks";
import { PlainButton } from "@/components/PlainButton";

const NO_COMMENTS: ReviewComment[] = [];

/**
 * Revisão da worktree de uma tarefa. Sem `open`, tem o próprio botão; com `open` e
 * `onOpenChange`, quem abre é o chamador (o menu de um cartão do quadro).
 */
export function ReviewDialog({
  task,
  worktree,
  open: controlled,
  onOpenChange,
}: {
  task: Pick<Task, "id" | "status" | "session_id">;
  worktree: TaskWorktree;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const [uncontrolled, setUncontrolled] = useState(false);
  const [scope, setScope] = useState<"all" | "last_turn">("all");
  const open = controlled ?? uncontrolled;
  const setOpen = onOpenChange ?? setUncontrolled;
  const hasTurnDiff = worktree.state === "active" && !!worktree.turn_base_tree;
  const effectiveScope = hasTurnDiff ? scope : "all";
  const review = useTaskReview(task.id, open && worktree.state !== "discarded", 0, undefined, effectiveScope);
  // Mesclar leva tudo, qualquer que seja o recorte mostrado (em "Tudo", é a mesma consulta).
  const all = useTaskReview(task.id, open && worktree.state === "active");
  const whole = all.data;
  // O merge segue o histórico do git e não depende da base: sem o diff, ele continua valendo, como no daemon.
  const blind = isStartUnknown(all.error);
  const queryClient = useQueryClient();
  // O turno acabou (ou outro começou) com a revisão montada: a pasta mudou, e o merge levaria o que a tela não mostrou.
  const seenStatus = useRef(task.status);
  useEffect(() => {
    if (seenStatus.current === task.status) return;
    seenStatus.current = task.status;
    void queryClient.invalidateQueries({ queryKey: keys.review(task.id) });
  }, [queryClient, task.id, task.status]);
  const merge = useMergeWorktree();
  const discard = useDiscardWorktree();
  const data = review.data;
  const active = worktree.state === "active";
  const idle = isIdle(task.status);
  // Mesclar e descartar esperam o trabalho acabar, com as entregas das subtarefas.
  const settled = isSettled(task.status);
  const busy = merge.isPending || discard.isPending;
  const target = (whole ?? data)?.target_branch;
  // Comentários por linha: ficam só na memória até virarem uma mensagem para o agent. No rascunho da tarefa,
  // porque a revisão aberta por um menu ou pela fila é desmontada ao fechar.
  const [comments, setComments] = useDraftState(taskDraftScope(task.id), "reviewComments", NO_COMMENTS);
  const [sending, setSending] = useState(false);
  const canComment = active && canResume(task);
  // Comentários de um arquivo que o diff mostrado não tem (o turno seguinte o desfez, ou o recorte não o alcança): ainda
  // serão enviados, então precisam aparecer para poder ser tirados.
  const elsewhere = data ? comments.filter((c) => !data.files.some((file) => file.path === c.path)) : [];
  const downloadPatch = async () => {
    try {
      saveBlob(await api.taskPatch(task.id), `${t("export.taskFile")}-${task.id.slice(0, 8)}.patch`);
    } catch (e) {
      toast.error(t("review.patchError"), { description: e instanceof Error ? e.message : undefined });
    }
  };

  const sendComments = async () => {
    setSending(true);
    try {
      await api.sendMessage(task.id, reviewMessage(comments, t("review.commentsIntro"), t("review.removedLine")));
      void refreshTaskCommands(queryClient, task.id);
      // Sai o que foi enviado: o que se comentou enquanto o envio corria fica para o próximo.
      setComments((current) => {
        const left = current.filter((c) => !comments.includes(c));
        return left.length ? left : NO_COMMENTS;
      });
      setOpen(false);
      toast.success(t("review.commentsSent", { count: comments.length }));
    } catch (e) {
      toast.error(t("review.commentsError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setSending(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => setOpen(next)}>
      {controlled === undefined && (
        <DialogTrigger disabled={worktree.state === "discarded"}>
          <GitBranchIcon aria-hidden /> {t("review.open")}
        </DialogTrigger>
      )}
      <DialogBackdrop />
      <DialogContent className="modal-lg">
        <div className="flex flex-col gap-1 pe-8">
          <DialogTitle className="text-lg font-semibold">{t("review.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">
            {t(`review.description.${worktree.state}`, { branch: worktree.branch })}
          </DialogDescription>
        </div>

        {hasTurnDiff && (
          <div role="group" aria-label={t("review.scope.all")} className="border-line bg-muted/40 inline-flex self-start rounded-md border p-0.5 text-xs">
            <PlainButton
              aria-pressed={effectiveScope === "all"}
              onClick={() => setScope("all")}
              className={effectiveScope === "all"
                ? "bg-bg text-fg rounded-xs px-2 py-0.5 font-medium shadow-2xs"
                : "text-muted-fg hover:text-fg rounded-xs px-2 py-0.5"}
            >
              {t("review.scope.all")}
            </PlainButton>
            <PlainButton
              aria-pressed={effectiveScope === "last_turn"}
              onClick={() => setScope("last_turn")}
              className={effectiveScope === "last_turn"
                ? "bg-bg text-fg rounded-xs px-2 py-0.5 font-medium shadow-2xs"
                : "text-muted-fg hover:text-fg rounded-xs px-2 py-0.5"}
            >
              {t("review.scope.lastTurn")}
            </PlainButton>
          </div>
        )}
        {review.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("review.loading")}</p>}
        {review.isError && <p role="alert" className="text-failed text-sm">{review.error.message}</p>}
        <ReviewChecks taskId={task.id} enabled={open && !!data && data.files.length > 0} />
        {data && (
          <>
            <div className="flex flex-wrap items-center gap-2">
              <p className="me-auto text-sm">
                {t("review.summary", { count: data.files.length + data.omitted })}{" "}
                <span className="text-completed tabular-nums">+{data.additions}</span>{" "}
                <span className="text-failed tabular-nums">−{data.deletions}</span>
              </p>
              {data.files.length > 0 && (
                <Button onClick={() => void downloadPatch()}>
                  <DownloadIcon aria-hidden /> {t("review.downloadPatch")}
                </Button>
              )}
            </div>
            <ul aria-label={t("review.files")} className="flex min-h-0 flex-col gap-2 overflow-y-auto overscroll-y-contain">
              {data.files.map((file) => (
                <li key={file.path}>
                  <FileCard
                    file={file}
                    defaultOpen={data.files.length <= 3}
                    commenting={canComment ? { path: file.path, comments, onChange: setComments } : undefined}
                  />
                </li>
              ))}
              {data.omitted > 0 && (
                <li className="text-muted-fg text-sm">{t("review.omitted", { count: data.omitted })}</li>
              )}
              {canComment && elsewhere.length > 0 && (
                <li className="flex flex-col gap-1">
                  <p className="text-muted-fg text-sm">{t("review.commentsElsewhere")}</p>
                  {elsewhere.map((comment) => (
                    <div key={`${comment.path}:${comment.line}:${comment.text}`} className="border-primary bg-muted flex items-start gap-2 rounded-md border-s-2 px-2 py-1 text-sm whitespace-pre-wrap">
                      <span className="text-muted-fg shrink-0 font-mono text-xs">{comment.path}:{comment.line}</span>
                      <span className="min-w-0 flex-1 break-words">{comment.text}</span>
                      <PlainButton
                        aria-label={t("review.removeComment", { line: comment.line })}
                        title={t("review.removeComment", { line: comment.line })}
                        onClick={() => setComments((current) => current.filter((c) => c !== comment))}
                        className="text-muted-fg hover:text-fg shrink-0"
                      >
                        <XIcon aria-hidden className="size-3.5" />
                      </PlainButton>
                    </div>
                  ))}
                </li>
              )}
            </ul>
          </>
        )}

        {active && (
          <div className="flex flex-wrap items-center justify-end gap-2">
            {!settled && <p className="text-muted-fg me-auto text-sm">{t(idle ? "review.unsettled" : "review.running")}</p>}
            {canComment && comments.length > 0 && (
              <Button
                title={idle ? undefined : t("review.running")}
                onClick={() => void sendComments()} disabled={!idle || sending}
              >
                <SendIcon aria-hidden /> {t("review.sendComments", { count: comments.length })}
              </Button>
            )}
            {settled && data && target == null && (
              <p className="text-cancelled me-auto text-sm">{t("review.detachedHead")}</p>
            )}
            <Confirm
              trigger={<><Trash2Icon aria-hidden /> {t("review.discard")}</>}
              triggerClassName="text-failed"
              disabled={!settled || busy}
              title={t("review.discardTitle")}
              description={t("review.discardDescription", { branch: worktree.branch })}
              confirm={t("review.discard")}
              destructive
              onConfirm={() =>
                discard
                  .mutateAsync(task.id)
                  .then(() => setOpen(false))
                  .catch((e: Error) => toast.error(t("review.discardError"), { description: e.message }))
              }
            />
            <Confirm
              trigger={<><GitMergeIcon aria-hidden /> {target ? t("review.mergeInto", { branch: target }) : t("review.merge")}</>}
              triggerClassName="bg-primary text-primary-fg border-primary"
              disabled={!settled || busy || !(blind || (whole && whole.files.length > 0 && target != null))}
              title={t("review.mergeTitle")}
              description={blind ? t("review.mergeBlind") : t("review.mergeDescription", { branch: target ?? "" })}
              confirm={t("review.merge")}
              onConfirm={() =>
                merge
                  .mutateAsync(task.id)
                  .then(() => {
                    toast.success(target ? t("review.merged", { branch: target }) : t("review.mergedBlind"));
                    setOpen(false);
                  })
                  .catch((e: Error) => toast.error(t("review.mergeError"), { description: e.message }))
              }
            />
          </div>
        )}

        <DialogClose aria-label={t("review.close")} className="absolute end-3 top-3">
          <XIcon aria-hidden />
        </DialogClose>
      </DialogContent>
    </Dialog>
  );
}

export function FileCard({ file, defaultOpen, commenting }: { file: FileDiff; defaultOpen: boolean; commenting?: PatchComments }) {
  const { t } = useTranslation();
  return (
    <Collapsible defaultOpen={defaultOpen} className="border-line rounded-lg border">
      <CollapsibleTrigger className="h-auto w-full justify-start gap-3 border-0 bg-transparent px-3 py-2 text-start">
        <span className="text-muted-fg shrink-0 text-xs">{t(`review.change.${file.change}`)}</span>
        <code className="min-w-0 flex-1 truncate bg-transparent font-mono text-xs" title={file.path}>
          {file.old_path ? `${file.old_path} → ${file.path}` : file.path}
        </code>
        <span className="shrink-0 text-xs tabular-nums">
          <span className="text-completed">+{file.additions}</span>{" "}
          <span className="text-failed">−{file.deletions}</span>
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="border-line border-t">
          {file.binary ? (
            <p className="text-muted-fg p-3 text-sm">{t("review.binary")}</p>
          ) : (
            <FilePatch text={file.patch} commenting={commenting} />
          )}
          {file.truncated && <p className="text-muted-fg border-line border-t p-3 text-sm">{t("review.truncated")}</p>}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

export function Confirm({
  open, setOpen,
  trigger,
  triggerClassName,
  triggerVariant,
  triggerHint,
  disabled,
  title,
  description,
  confirm,
  destructive,
  onConfirm,
}: {
  open?: boolean;
  setOpen?: (open: boolean) => void;
  trigger: React.ReactNode;
  triggerClassName?: string;
  triggerVariant?: "solid";
  /** A dica do botão, como o motivo de ele estar desligado. */
  triggerHint?: string;
  disabled: boolean;
  title: string;
  description: string;
  confirm: string;
  destructive?: boolean;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  return (
    <AlertDialog open={open} onOpenChange={(open, details) => {
      setOpen?.(open);
      if (!open && details.returnValue === "confirm") onConfirm();
    }}>
      <AlertDialogTrigger disabled={disabled} className={triggerClassName} data-variant={triggerVariant} title={triggerHint}>{trigger}</AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{title}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{description}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className={destructive ? "text-failed" : undefined}>{confirm}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
