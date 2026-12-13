import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useParams } from "@tanstack/react-router";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, isIdle, isSettled, type Task } from "@/api";
import { useAnnotateTask, useCancelTask, useDeleteTask, useTaskTree, useRetryTask } from "@/lib/daemon";
import { descendants } from "@/lib/task-tree";
import { taskName } from "@/lib/task-name";
import { useTaskExport } from "../TaskExport";
import { ActionMenu } from "./ActionMenu";

export function TaskMenu({ task, children }: { task: Task; children: ReactNode }) {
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
    <ActionMenu target={{
      kind: "task", task, open: () => open(task.id),
      pinning: pin.isPending,
      pin: () => pin.mutate({ id: task.id, pinned: !task.pinned }, { onError: error("task.annotateError") }),
      pending: retry.isPending || cancel.isPending,
      retry: () => retry.mutate(task.id, { onSuccess: (next) => open(next.id), onError: error("task.retryError") }),
      cancel: () => setConfirm(true),
      remove: () => setRemove(true),
      exportTask: () => void exportTask("download"),
    }}>{children}</ActionMenu>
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
