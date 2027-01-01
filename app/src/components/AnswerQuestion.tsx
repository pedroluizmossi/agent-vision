import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { SendHorizontalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import type { Task } from "@/api";
import { optionAnswer, type AskedQuestion, type UserQuestion } from "@/lib/asked-question";
import { cx } from "@/lib/cx";
import { useAnswerQuestion, useIgnoreQuestion } from "@/lib/daemon";
import { useRemoteConversation } from "@/lib/daemon/remote-conversation";
import { taskDraftScope, useDraftState } from "@/lib/drafts";

/** As opções que o agent deu, uma por botão. A resposta é uma mensagem comum da conversa. */
export function AnswerOptions({ asked, disabled, onAnswer }: {
  asked: AskedQuestion;
  disabled: boolean;
  onAnswer: (option: AskedQuestion["options"][number]) => void;
}) {
  const { t } = useTranslation();
  if (!asked.options.length) return null;
  return (
    <div role="group" aria-label={asked.question || t("question.title")} className="flex flex-col gap-1">
      {asked.options.map((option) => (
        <Button
          key={option.letter}
          disabled={disabled}
          onClick={() => onAnswer(option)}
          className={cx("h-auto w-full justify-start gap-2 px-2 py-1.5 text-start text-xs whitespace-normal", option.recommended && "border-primary")}
        >
          <span className="text-muted-fg shrink-0 font-semibold">{option.letter}</span>
          <span className="min-w-0 flex-1 break-words">{option.label}</span>
          {option.recommended && <span className="text-primary shrink-0">{t("question.recommended")}</span>}
        </Button>
      ))}
    </div>
  );
}

/** Responder a uma pergunta de uma tarefa: o texto, as opções e um campo para outra resposta. A registrada também se ignora. */
export function AnswerQuestion({ task, question: { number, asked, reason }, written }: {
  task: Pick<Task, "id" | "turns">;
  question: UserQuestion;
  /** No lugar do campo do cartão: na conversa, a resposta se escreve no campo dela. */
  written?: ReactNode;
}) {
  const { t } = useTranslation();
  const send = useAnswerQuestion();
  const ignore = useIgnoreQuestion();
  // Ignorar não está no que se pede a outra máquina.
  const canIgnore = !useRemoteConversation();
  const busy = send.isPending || ignore.isPending;
  // No rascunho da tarefa: fechar o popover ou trocar de tela não apaga o que foi escrito. A pergunta sem número é a do
  // turno: a do turno seguinte começa vazia.
  const [text, setText] = useDraftState(taskDraftScope(task.id), `answer:${number ?? `end:${task.turns}`}`, "");
  const answer = (value: string, option?: string) => {
    if (!value.trim() || busy) return;
    // A promessa resolve mesmo com o cartão já fora da tela; a recusa aparece embaixo e o texto fica.
    send.mutateAsync({ id: task.id, number, option, text: value.trim() }).then(() => setText(""), () => {});
  };
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-start gap-2">
        <p className="text-fg line-clamp-4 min-w-0 flex-1 text-sm break-words">{asked.question}</p>
        {number != null && canIgnore && (
          <Button
            disabled={busy}
            aria-label={t("question.ignoreNumber", { number })}
            title={t("question.ignoreHint")}
            onClick={() => ignore.mutate({ id: task.id, number })}
            className="text-muted-fg hover:text-fg h-auto shrink-0 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
          >
            {t("question.ignore")}
          </Button>
        )}
      </div>
      {number != null && asked.details && <p className="text-muted-fg line-clamp-4 text-xs break-words whitespace-pre-line">{asked.details}</p>}
      <AnswerOptions asked={asked} disabled={busy} onAnswer={(option) => answer(optionAnswer(option), option.letter)} />
      {reason && <p className="text-muted-fg text-xs break-words">{t("question.reason", { reason })}</p>}
      {written !== undefined ? written : <form className="flex items-center gap-1" onSubmit={(e) => { e.preventDefault(); answer(text); }}>
        <Input
          value={text}
          onChange={(e) => setText(e.currentTarget.value)}
          aria-label={t("question.other")}
          placeholder={t(asked.options.length ? "question.otherPlaceholder" : "question.answerPlaceholder")}
          className="h-7 min-w-0 flex-1 text-xs"
        />
        <Button type="submit" disabled={busy || !text.trim()} aria-label={t("question.sendAnswer")} title={t("question.sendAnswer")} className="h-7 px-2">
          <SendHorizontalIcon aria-hidden className="size-3.5" />
        </Button>
      </form>}
      {(send.error ?? ignore.error) && <p role="alert" className="text-failed text-xs">{(send.error ?? ignore.error)!.message}</p>}
    </div>
  );
}
