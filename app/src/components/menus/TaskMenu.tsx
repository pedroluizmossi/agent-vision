import { MenuContent, MenuItem } from "@ui-sdk/react/menu";
import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { CodeIcon, ColumnsIcon, MessageSquareReplyIcon, ForwardIcon } from "lucide-react";
import { MAX_COMPARE, compareCandidates } from "@/lib/compare";
import { useFollowUp } from "@/hooks/use-follow-up";
import { canMessage } from "@/lib/bulk";
import { sourceCommentLabel } from "@/lib/work-item-sources";
import { useOpenInEditor } from "../OpenInEditor";
import { OpenTerminalButton } from "../OpenTerminalButton";
import { StartNowButton } from "../WaitReason";
import { useTaskClose } from "../TaskClose";
import { RenameForm, PromoteChatButton } from "../ConversationActions";
import type { DialogController } from "../SourceCommentDialog";
import { ReviewDialog } from "../ReviewDialog";
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useParams } from "@tanstack/react-router";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, isIdle, isSettled, type Task } from "@/api";
import { useAnnotateTask, useCancelTask, useDeleteTask, useTaskTree, useRetryTask, useTasks, useTask } from "@/lib/daemon";
import { descendants } from "@/lib/task-tree";
import { taskName } from "@/lib/task-name";
import { useTaskExport } from "../TaskExport";
import { ActionContent, ContextRoot, copyText } from "./ActionMenu";
import { defineControl } from "@/lib/control-actions";

const buttonAction = defineControl("taskMenu.button", "followUp.button");
const openAction = defineControl("taskMenu.open", "compare.open");
const commentAction = defineControl("taskMenu.comment", "contextMenu.actions");
const editorOpenAction = defineControl("taskMenu.editorOpen", "editor.open");
const toggleClosedAction = defineControl("taskMenu.toggleClosed", "contextMenu.actions");


/** `followUp` ausente: só com a tarefa parada e aberta (o menu de contexto). */
export function TaskMoreItems({ task, comment, followUp = isIdle(task.status) && !task.closed_at }: {
  task: Task; comment: DialogController; followUp?: boolean;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const compareWith = compareCandidates(task, useTasks().data ?? []);
  const continueTask = useFollowUp(task);
  const openInEditor = useOpenInEditor({ task: task.id });
  return <>
    {followUp && (
      <MenuItem {...buttonAction.item(continueTask.open, { disabled: continueTask.busy })}>
        <ForwardIcon aria-hidden className="size-3.5" /> {t("followUp.button")}
      </MenuItem>
    )}
    {compareWith.length > 0 && (
      <MenuItem
        {...openAction.item(() =>
          void navigate({
            to: "/compare",
            search: { ids: [task.id, ...compareWith.map((c) => c.id)].slice(0, MAX_COMPARE).join(",") },
          }))}
      >
        <ColumnsIcon aria-hidden className="size-3.5" /> {t("compare.open")}
      </MenuItem>
    )}
    {task.source && (
      <MenuItem {...commentAction.item(() => comment.open())}>
        <MessageSquareReplyIcon aria-hidden className="size-3.5" /> {sourceCommentLabel(t, task.source.provider)}
      </MenuItem>
    )}
    <MenuItem {...editorOpenAction.item(() => void openInEditor())}>
      <CodeIcon aria-hidden className="size-3.5" /> {t("editor.open")}
    </MenuItem>
  </>;
}

export function TaskByIdMenu({ id, children, extra }: { id: string; children: ReactNode; extra?: ReactNode }) {
  return <ContextRoot content={(open) => <Lookup id={id} open={open} extra={extra} />}>{children}</ContextRoot>;
}

function Lookup({ id, open, extra }: { id: string; open: boolean; extra?: ReactNode }) {
  const query = useTask(id);
  const { t } = useTranslation();
  return query.data ? <TaskContent task={query.data} visible={open} extra={extra} /> :
    <MenuContent><MenuItem disabled>{t(query.isPending ? "review.loading" : "contextMenu.missing")}</MenuItem>{extra}</MenuContent>;
}

type TaskActions = { task: Task; extra?: ReactNode; onRetry?: () => void; onMerge?: () => void; onCancel?: () => void };

export function TaskMenu({ children, ...props }: TaskActions & { children: ReactNode }) {
  return <ContextRoot content={(open) =>
    <TaskContent {...props} visible={open} />}>{children}</ContextRoot>;
}

function TaskContent({ task, visible, extra, onRetry, onCancel, onMerge }: TaskActions & { visible: boolean }) {
  const [rename, setRename] = useState(false);
  const [review, setReview] = useState(false);
  const close = useTaskClose(task);
  const { t } = useTranslation();
  const navigate = useNavigate();
  const pin = useAnnotateTask();
  const retry = useRetryTask();
  const cancel = useCancelTask();
  const [confirm, setConfirm] = useState(false);
  const [remove, setRemove] = useState(false);
  const exportTask = useTaskExport(task);
  const open = (id: string) => void navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s });
  const error = (key: string) => (e: Error) => toast.error(t(key), { description: e.message });
  return <>
    <ActionContent open={visible} target={{
      kind: "task", task, merge: onMerge, open: () => open(task.id),
      pinning: pin.isPending,
      pin: () => pin.mutate({ id: task.id, pinned: !task.pinned }, { onError: error("task.annotateError") }),
      pending: retry.isPending || cancel.isPending,
      retry: onRetry ?? (() => retry.mutate(task.id, { onSuccess: (next) => open(next.id), onError: error("task.retryError") })),
      cancel: onCancel ?? (() => setConfirm(true)),
      remove: () => setRemove(true),
      exportTask: (action) => void exportTask(action),
      copyPrompt: () => void copyText(task.prompt),
      rename: () => setRename(true),
      review: () => setReview(true),
    }} extra={<>
      {task.chat && <PromoteChatButton menu task={task} />}
      <StartNowButton menu task={task} />
      <MenuItem title={close.hint} {...toggleClosedAction.item(() => void close.toggle(), { disabled: close.disabled })}>{close.label}</MenuItem>
      <TaskMoreItems task={task} comment={close.comment} />
      {!task.closed_at && canMessage(task) && <OpenTerminalButton menu target={{
        agent: task.agent, cwd: task.worktree?.dir ?? task.cwd, session_id: task.session_id, task_id: task.id,
      }} />}
      {extra}
    </>} />
    {close.dialog}
    {review && task.worktree && <ReviewDialog task={task} worktree={task.worktree} open onOpenChange={setReview} />}
    {rename && <Dialog open onOpenChange={setRename}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <RenameForm task={task} close={() => setRename(false)} heading={<DialogTitle>{t("task.rename")}</DialogTitle>} />
      </DialogContent>
    </Dialog>}
    {remove && <RemoveFromMenu task={task} close={() => setRemove(false)} />}
    {confirm && <AlertDialog open onOpenChange={(next, details) => {
      setConfirm(next);
      if (!next && details.returnValue === "confirm" && !isSettled(task.status)) {
        cancel.mutate(task.id, { onError: error("task.cancelError") });
      }
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle>{t("task.cancelAllTitle")}</AlertDialogTitle>
        <AlertDialogDescription>{t("contextMenu.stop", { name: taskName(task) })}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("shortcuts.close")}</AlertDialogClose>
          <AlertDialogClose value="confirm" data-agent-confirm={t("task.cancelConfirm")} disabled={isSettled(task.status)} className="text-failed">{t("task.cancelAll")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>}
  </>;
}

function RemoveFromMenu({ task, close }: { task: Task; close: () => void }) {
  const tree = useTaskTree(task);
  return <DeleteTaskDialog task={task} subtasks={tree.data && descendants(tree.data, task.id).length} close={close} />;
}

export function DeleteTaskDialog({ task, subtasks, close }: {
  task: Task; subtasks?: number; close: () => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { taskId } = useParams({ strict: false });
  const remove = useDeleteTask();
  return (
    <AlertDialog open onOpenChange={(open, details) => {
      if (open) return;
      close();
      if (details.returnValue !== "confirm" || !isIdle(task.status)) return;
      remove.mutateAsync(task.id)
        .then(() => taskId === task.id && void navigate({ to: "/", search: (s) => s }))
        .catch((e: Error) => toast.error(t("task.deleteError"), { description: e.message }));
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("task.deleteTitle")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          <strong>{taskName(task)}</strong>{" "}
          {t("task.deleteDescription", { agent: AGENT_LABEL[task.agent] })}
          {subtasks == null ? " " + t("contextMenu.deleteChildren")
            : subtasks > 0 && " " + t("task.deleteSubtasks", { count: subtasks })}
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" disabled={!isIdle(task.status)} data-agent-confirm={t("task.deleteTitle")} className="text-failed">{t("task.deleteConfirm")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
