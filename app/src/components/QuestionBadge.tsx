import { useTranslation } from "react-i18next";
import { MessageCircleQuestionIcon } from "lucide-react";
import type { Task } from "@/api";
import { cx } from "@/lib/cx";

/** A tarefa terminou o turno com uma pergunta (`Task.asking`, ADR 0026): o trabalho não acabou. */
export function QuestionBadge({ task, className }: { task: Task; className?: string }) {
  const { t } = useTranslation();
  if (!task.asking) return null;
  return (
    <span role="status" title={task.summary ?? undefined} className={cx("text-waiting inline-flex items-center gap-1 text-xs", className)}>
      <MessageCircleQuestionIcon aria-hidden className="size-3" /> {t("question.badge")}
    </span>
  );
}
