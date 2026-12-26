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
export function ClosedNotice({ reopen }: { /** Onde o cabeçalho não traz o botão de reabrir (`ChatView`). */ reopen?: Task }) {
  const { t } = useTranslation();
  return (
    <div className="text-muted-fg border-line flex flex-wrap items-center justify-center gap-3 border-t px-4 py-3 text-sm">
      <p role="status">{t("taskClose.notice")}</p>
      {reopen && <CloseTaskButton task={reopen} />}
    </div>
  );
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
