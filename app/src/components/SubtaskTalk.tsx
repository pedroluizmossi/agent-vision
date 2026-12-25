import { panelsAsText } from "@/lib/agent-panel-text";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { MessageCircleQuestionIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { Markdown } from "@/components/Content";
import { askedQuestion, questionsForUser } from "@/lib/asked-question";
import { cx } from "@/lib/cx";

/** Acima disto a pergunta abre recolhida: o agent às vezes emenda o relatório inteiro nela. */
const LONG_CHARS = 400;
const LONG_LINES = 5;

/**
 * A pergunta com que a tarefa terminou o turno (`Task.asking`, com o texto no `summary`, ADR 0026): o trabalho não
 * acabou e alguém precisa responder. Os avisos e o resto da conversa entre as tarefas ficam na aba Comunicação. Só mostra; a regra é do
 * daemon. O texto é o mesmo da última mensagem da conversa, logo abaixo: aqui ele sai em Markdown e com altura
 * limitada, para o aviso não empurrar a conversa para fora da tela.
 */
export function SubtaskTalk({ task }: { task: Task }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  // Com opções, a pergunta do usuário já está nos botões acima do campo; a registrada tem o cartão dela.
  if (!task.asking || !task.summary) return null;
  const ending = task.parent_id ? askedQuestion(task.summary) : questionsForUser(task).find((q) => q.number === null)?.asked;
  if (!ending || (!task.parent_id && ending.options.length)) return null;
  const long = task.summary.length > LONG_CHARS || task.summary.split("\n").length > LONG_LINES;
  return (
    <section aria-label={t("question.title")} className="border-line bg-muted flex flex-col gap-1 rounded-md border p-2 text-sm">
      <span className="text-waiting inline-flex items-center gap-1.5 font-medium">
        <MessageCircleQuestionIcon aria-hidden className="size-4" /> {t("question.title")}
      </span>
      <div data-question-text className={cx("min-w-0 break-words", long && (open ? "max-h-[40vh] overflow-y-auto" : "max-h-24 overflow-hidden"))}>
        <Markdown text={panelsAsText(task.summary)} />
      </div>
      {long && (
        <Button onClick={() => setOpen(!open)} aria-expanded={open}
          className="text-muted-fg h-auto self-start border-transparent bg-transparent px-0 py-0 text-xs underline shadow-none">
          {t(open ? "question.less" : "question.more")}
        </Button>
      )}
      <span className="text-muted-fg text-xs">{t(task.parent_id ? "question.hintSubtask" : "question.hint")}</span>
    </section>
  );
}
