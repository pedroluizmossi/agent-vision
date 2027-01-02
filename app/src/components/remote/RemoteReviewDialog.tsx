import { useState } from "react";
import { useTranslation } from "react-i18next";
import { GitBranchIcon, GitMergeIcon, SendIcon, Trash2Icon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { isSettled, type RemoteAction, type RemoteTask, type TaskWorktree } from "@/api";
import { useRemoteAction, useRemoteReview } from "@/lib/daemon";
import { taskDraftScope, useDraftState } from "@/lib/drafts";
import { remoteBlock } from "@/lib/remote-tasks";
import { reviewMessage, type ReviewComment } from "@/lib/review-comments";
import { Confirm, FileCard } from "@/components/ReviewDialog";

const NO_COMMENTS: ReviewComment[] = [];

/** A revisão da worktree de uma tarefa de outra máquina, com as peças da local. O diff vem de lá a cada abertura. */
export function RemoteReviewDialog({ remote, worktree }: { remote: RemoteTask; worktree: TaskWorktree }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const machine = remote.machine_name;
  // O diff não fica guardado aqui: sem a permissão ou sem a máquina, não há o que abrir.
  const unseen = remote.detached ? "remote.block.detached" : remote.withheld ? "remote.block.withheld" : !remote.permissions.includes("review") ? "remote.block.review" : !remote.online ? "remote.block.offline" : null;
  const review = useRemoteReview(remote, open && !unseen && worktree.state !== "discarded");
  const act = useRemoteAction(remote.id);
  const [comments, setComments] = useDraftState(taskDraftScope(remote.id), "reviewComments", NO_COMMENTS);
  const data = review.data?.review;
  const settled = !!remote.task && isSettled(remote.task.status);
  const blocked = remoteBlock(remote, "merge");
  const target = data?.target_branch;
  const canComment = worktree.state === "active" && !remoteBlock(remote, "message");
  const run = (action: RemoteAction, done: string, failed: string) => act.mutateAsync(action).then(() => {
    toast.success(done);
    setOpen(false);
  }).catch((e: Error) => toast.error(failed, { description: e.message }));
  const sendComments = () => void act.mutateAsync({ type: "message", text: reviewMessage(comments, t("review.commentsIntro"), t("review.removedLine")) }).then(() => {
    setComments(NO_COMMENTS);
    setOpen(false);
    toast.success(t("review.commentsSent", { count: comments.length }));
  }).catch((e: Error) => toast.error(t("review.commentsError"), { description: e.message }));

  return (
    <Dialog open={open} onOpenChange={(next) => setOpen(next)}>
      <DialogTrigger disabled={!!unseen || worktree.state === "discarded"} title={unseen ? t(unseen, { machine }) : undefined}>
        <GitBranchIcon aria-hidden /> {t("review.open")}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-lg">
        <div className="flex flex-col gap-1 pe-8">
          <DialogTitle className="text-lg font-semibold">{t("remote.review.title", { machine })}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t(`review.description.${worktree.state}`, { branch: worktree.branch })}</DialogDescription>
        </div>
        {unseen && <p role="status" className="text-cancelled text-sm">{t(unseen, { machine })}</p>}
        {!unseen && review.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("review.loading")}</p>}
        {review.isError && <p role="alert" className="text-failed text-sm">{review.error.message}</p>}
        {data && (
          <>
            <p className="text-sm">
              {t("review.summary", { count: data.files.length + data.omitted })}{" "}
              <span className="text-completed tabular-nums">+{data.additions}</span>{" "}
              <span className="text-failed tabular-nums">−{data.deletions}</span>
            </p>
            {review.data?.truncated && <p className="text-muted-fg text-sm">{t("remote.review.truncated")}</p>}
            <ul aria-label={t("review.files")} className="flex min-h-0 flex-col gap-2 overflow-y-auto overscroll-y-contain">
              {data.files.map((file) => (
                <li key={file.path}>
                  <FileCard file={file} defaultOpen={data.files.length <= 3} commenting={canComment ? { path: file.path, comments, onChange: setComments } : undefined} />
                </li>
              ))}
              {data.omitted > 0 && <li className="text-muted-fg text-sm">{t("review.omitted", { count: data.omitted })}</li>}
            </ul>
          </>
        )}
        {worktree.state === "active" && (
          <div className="flex flex-wrap items-center justify-end gap-2">
            {(blocked || !settled) && <p className="text-muted-fg me-auto text-sm">{blocked ? t(blocked, { machine }) : t("review.running")}</p>}
            {settled && data && target == null && <p className="text-cancelled me-auto text-sm">{t("review.detachedHead")}</p>}
            {canComment && comments.length > 0 && (
              <Button onClick={sendComments} disabled={act.isPending}><SendIcon aria-hidden /> {t("review.sendComments", { count: comments.length })}</Button>
            )}
            <Confirm
              trigger={<><Trash2Icon aria-hidden /> {t("review.discard")}</>} triggerClassName="text-failed" disabled={!!blocked || !settled || act.isPending}
              title={t("review.discardTitle")} description={t("review.discardDescription", { branch: worktree.branch })} confirm={t("review.discard")} destructive
              onConfirm={() => void run({ type: "discard" }, t("remote.review.discarded", { machine }), t("review.discardError"))}
            />
            <Confirm
              trigger={<><GitMergeIcon aria-hidden /> {target ? t("review.mergeInto", { branch: target }) : t("review.merge")}</>}
              triggerClassName="bg-primary text-primary-fg border-primary" disabled={!!blocked || !settled || act.isPending || !data?.files.length || target == null}
              title={t("review.mergeTitle")} description={t("remote.review.mergeDescription", { branch: target ?? "", machine })} confirm={t("review.merge")}
              onConfirm={() => void run({ type: "merge" }, t("review.merged", { branch: target ?? "" }), t("review.mergeError"))}
            />
          </div>
        )}
        <DialogClose aria-label={t("review.close")} className="absolute end-3 top-3"><XIcon aria-hidden /></DialogClose>
      </DialogContent>
    </Dialog>
  );
}
