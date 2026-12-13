import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { createDialogController } from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { CircleCheckIcon, RotateCcwIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { useCloseTask } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { SourceCommentDialog } from "./SourceCommentDialog";
import { defineControl } from "@/lib/control-actions";

const toggleAction = defineControl("taskClose.toggle", "contextMenu.actions");


/** Selo da tarefa encerrada pelo usuário, ou do pedido de encerrar no fim do turno. */
export function ClosedBadge({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.closed_at) return null;
  return (
    <span className="border-line text-muted-fg rounded-pill border px-2 py-0.5 text-xs">
      {t(isSettled(task.status) ? "taskClose.closed" : "taskClose.pending")}
    </span>
  );
}

/** No lugar do campo de mensagem de uma tarefa encerrada. */
export function ClosedNotice() {
  const { t } = useTranslation();
  return <p role="status" className="text-muted-fg border-line border-t px-4 py-3 text-center text-sm">{t("taskClose.notice")}</p>;
}

/** Encerrar e reabrir. Com item vinculado, encerrar abre o comentário para o usuário revisar; nada sai sozinho. */
export function useTaskClose(task: Task) {
  const { t } = useTranslation();
  const close = useCloseTask();
  const ask = useUserSettings().commentOnClose === "ask";
  const [comment] = useState(() => createDialogController());
  const settled = isSettled(task.status);
  const closed = task.closed_at != null;
  const inReview = task.status === "review";
  const label = closed
    ? t(settled ? "taskClose.reopen" : "taskClose.undo")
    : t(settled ? "taskClose.close" : "taskClose.closeWhenDone");
  const toggle = () =>
    close.mutateAsync({ id: task.id, closed: !closed })
      .then((saved) => {
        if (ask && !saved.commented_at && saved.closed_at && isSettled(saved.status) && saved.source) comment.open();
      })
      .catch((e: Error) => toast.error(t("taskClose.error"), { description: e.message }));
  return {
    label, toggle, closed, disabled: close.isPending || (inReview && !closed),
    hint: inReview && !closed ? t("taskClose.reviewFirst") : undefined,
    comment,
    dialog: task.source && <SourceCommentDialog task={task} controller={comment} />,
  };
}

export function CloseTaskButton({ task }: { task: Task }) {
  const { label, toggle, closed, disabled, hint, dialog } = useTaskClose(task);
  return (
    <>
      <Button title={hint}
        {...toggleAction.button(() => void toggle(), { disabled: disabled })}
      >
        {closed ? <RotateCcwIcon aria-hidden /> : <CircleCheckIcon aria-hidden />} {label}
      </Button>
      {dialog}
    </>
  );
}
