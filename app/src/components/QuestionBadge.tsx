import { useTranslation } from "react-i18next";
import { MessageCircleQuestionIcon } from "lucide-react";
import type { Task } from "@/api";
import { asksUser, questionText } from "@/lib/asked-question";
import { cx } from "@/lib/cx";

/** A tarefa terminou o turno com uma pergunta (`Task.asking`, ADR 0026) ou deixou alguma registrada: o trabalho não acabou. */
export function QuestionBadge({ task, className }: { task: Pick<Task, "asking" | "summary" | "questions" | "status">; className?: string }) {
  const { t } = useTranslation();
  if (!asksUser(task)) return null;
  return (
    <span role="status" title={questionText(task) ?? task.summary ?? undefined} className={cx("text-waiting inline-flex items-center gap-1 text-xs", className)}>
      <MessageCircleQuestionIcon aria-hidden className="size-3" /> {t("question.badge")}
    </span>
  );
}
