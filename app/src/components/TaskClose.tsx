import { useTranslation } from "react-i18next";
import { CircleCheckIcon, RotateCcwIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { closeTitle } from "@/lib/actions/tasks";
import { ActionButton } from "./ActionButton";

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

/** Encerrar e reabrir (`task.toggleClosed`); com item vinculado, o `TaskActionHost` abre o comentário depois. */
export function CloseTaskButton({ task }: { task: Task }) {
  const { t } = useTranslation();
  const closed = task.closed_at != null;
  const hint = task.status === "review" && !closed ? t("taskClose.reviewFirst") : undefined;
  return (
    <ActionButton id="task.toggleClosed" target={{ kind: "task", task }} hint={hint}>
      {closed ? <RotateCcwIcon aria-hidden /> : <CircleCheckIcon aria-hidden />} {t(closeTitle(task))}
    </ActionButton>
  );
}
