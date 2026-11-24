import { useState } from "react";
import { useTranslation } from "react-i18next";
import { GitBranchIcon, GitMergeIcon, Trash2Icon, XIcon } from "lucide-react";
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
import { isTerminal, type FileDiff, type Task, type TaskWorktree } from "@/api";
import { useDiscardWorktree, useMergeWorktree, useTaskReview } from "@/lib/daemon";
import { cx } from "@/lib/cx";

export function ReviewDialog({ task, worktree }: { task: Task; worktree: TaskWorktree }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const review = useTaskReview(task.id, open && worktree.state !== "discarded");
  const merge = useMergeWorktree();
  const discard = useDiscardWorktree();
  const data = review.data;
  const active = worktree.state === "active";
  const idle = isTerminal(task.status);
  const busy = merge.isPending || discard.isPending;
  const target = data?.target_branch;

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger disabled={worktree.state === "discarded"}>
        <GitBranchIcon aria-hidden /> {t("review.open")}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="flex max-h-[calc(100dvh-2rem)] w-[min(64rem,calc(100vw-2rem))] flex-col gap-4">
        <div className="flex flex-col gap-1 pe-8">
          <DialogTitle className="text-lg font-semibold">{t("review.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">
            {t(`review.description.${worktree.state}`, { branch: worktree.branch })}
          </DialogDescription>
        </div>

        {review.isPending && <p role="status" className="text-muted-fg text-sm">{t("review.loading")}</p>}
        {review.isError && <p role="alert" className="text-failed text-sm">{review.error.message}</p>}
        {data && (
          <>
            <p className="text-sm">
              {t("review.summary", { count: data.files.length + data.omitted })}{" "}
              <span className="text-completed tabular-nums">+{data.additions}</span>{" "}
              <span className="text-failed tabular-nums">−{data.deletions}</span>
            </p>
            <ul aria-label={t("review.files")} className="flex min-h-0 flex-col gap-2 overflow-y-auto overscroll-y-contain">
              {data.files.map((file) => (
                <li key={file.path}>
                  <FileCard file={file} defaultOpen={data.files.length <= 3} />
                </li>
              ))}
              {data.omitted > 0 && (
                <li className="text-muted-fg text-sm">{t("review.omitted", { count: data.omitted })}</li>
              )}
            </ul>
          </>
        )}

        {active && (
          <div className="flex flex-wrap items-center justify-end gap-2">
            {!idle && <p className="text-muted-fg me-auto text-sm">{t("review.running")}</p>}
            {idle && data && target == null && (
              <p className="text-cancelled me-auto text-sm">{t("review.detachedHead")}</p>
            )}
            <Confirm
              trigger={<><Trash2Icon aria-hidden /> {t("review.discard")}</>}
              triggerClassName="text-failed"
              disabled={!idle || busy}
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
              disabled={!idle || busy || !data || data.files.length === 0 || target == null}
              title={t("review.mergeTitle")}
              description={t("review.mergeDescription", { branch: target ?? "" })}
              confirm={t("review.merge")}
              onConfirm={() =>
                merge
                  .mutateAsync(task.id)
                  .then(() => {
                    toast.success(t("review.merged", { branch: target ?? "" }));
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

function FileCard({ file, defaultOpen }: { file: FileDiff; defaultOpen: boolean }) {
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
      <CollapsiblePanel className="border-line border-t">
        {file.binary ? (
          <p className="text-muted-fg p-3 text-sm">{t("review.binary")}</p>
        ) : (
          <Patch text={file.patch} />
        )}
        {file.truncated && <p className="text-muted-fg border-line border-t p-3 text-sm">{t("review.truncated")}</p>}
      </CollapsiblePanel>
    </Collapsible>
  );
}

// Pula o cabeçalho do git (`diff --git`, `index`, `---`, `+++`): o caminho já está no título.
function Patch({ text }: { text: string }) {
  const lines = text.split("\n");
  const start = Math.max(0, lines.findIndex((line) => line.startsWith("@@")));
  if (lines.at(-1) === "") lines.pop();
  return (
    <pre className="overflow-x-auto py-2 font-mono text-xs leading-5">
      {lines.slice(start).map((line, i) => (
        <span
          // As linhas de um patch não têm identidade além da posição.
          key={i}
          className={cx(
            "block min-w-max px-3",
            line.startsWith("+") && "bg-completed/15",
            line.startsWith("-") && "bg-failed/15",
            line.startsWith("@@") && "text-muted-fg",
          )}
        >
          {line || " "}
        </span>
      ))}
    </pre>
  );
}

function Confirm({
  trigger,
  triggerClassName,
  disabled,
  title,
  description,
  confirm,
  destructive,
  onConfirm,
}: {
  trigger: React.ReactNode;
  triggerClassName?: string;
  disabled: boolean;
  title: string;
  description: string;
  confirm: string;
  destructive?: boolean;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  return (
    <AlertDialog onOpenChange={(open, details) => {
      if (!open && details.returnValue === "confirm") onConfirm();
    }}>
      <AlertDialogTrigger disabled={disabled} className={triggerClassName}>{trigger}</AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="flex w-[min(28rem,calc(100vw-2rem))] flex-col gap-4">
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
