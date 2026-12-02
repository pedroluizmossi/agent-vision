import { useTranslation } from "react-i18next";
import { MessageCircleQuestionIcon } from "lucide-react";
import type { Task } from "@/api";

/**
 * A pergunta com que a tarefa terminou o turno (`Task.asking`, com o texto no `summary`, ADR 0026): o trabalho não
 * acabou e alguém precisa responder. Os avisos e o resto da conversa entre as tarefas ficam na aba Comunicação. Só mostra; a regra é do
 * daemon.
 */
export function SubtaskTalk({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.asking || !task.summary) return null;
  return (
    <section aria-label={t("question.title")} className="border-line bg-muted flex flex-col gap-1 rounded-md border p-2 text-sm">
      <span className="text-waiting inline-flex items-center gap-1.5 font-medium">
        <MessageCircleQuestionIcon aria-hidden className="size-4" /> {t("question.title")}
      </span>
      <p className="break-words whitespace-pre-wrap">{task.summary}</p>
      <span className="text-muted-fg text-xs">{t(task.parent_id ? "question.hintSubtask" : "question.hint")}</span>
    </section>
  );
}
