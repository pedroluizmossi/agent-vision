import { useState } from "react";
import { useTranslation } from "react-i18next";
import { SendHorizontalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import type { Task } from "@/api";
import { optionAnswer, type AskedQuestion } from "@/lib/asked-question";
import { cx } from "@/lib/cx";
import { useSendMessage } from "@/lib/daemon";

/** As opções que o agent deu, uma por botão. A resposta é uma mensagem comum da conversa. */
export function AnswerOptions({ asked, disabled, onAnswer }: {
  asked: AskedQuestion;
  disabled: boolean;
  onAnswer: (text: string) => void;
}) {
  const { t } = useTranslation();
  if (!asked.options.length) return null;
  return (
    <div role="group" aria-label={asked.question || t("question.title")} className="flex flex-col gap-1">
      {asked.options.map((option) => (
        <Button
          key={option.letter}
          disabled={disabled}
          onClick={() => onAnswer(optionAnswer(option))}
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

/** Responder à pergunta de uma tarefa sem abrir a conversa: as opções e um campo para outra resposta. */
export function AnswerQuestion({ task, asked }: { task: Task; asked: AskedQuestion }) {
  const { t } = useTranslation();
  const send = useSendMessage();
  const [text, setText] = useState("");
  const answer = (value: string) => {
    if (value.trim() && !send.isPending) send.mutate({ id: task.id, text: value.trim() });
  };
  return (
    <div className="flex flex-col gap-1.5">
      <p className="text-fg line-clamp-4 text-sm break-words">{asked.question}</p>
      <AnswerOptions asked={asked} disabled={send.isPending} onAnswer={answer} />
      <form className="flex items-center gap-1" onSubmit={(e) => { e.preventDefault(); answer(text); }}>
        <Input
          value={text}
          onChange={(e) => setText(e.currentTarget.value)}
          aria-label={t("question.other")}
          placeholder={t(asked.options.length ? "question.otherPlaceholder" : "question.answerPlaceholder")}
          className="h-7 min-w-0 flex-1 text-xs"
        />
        <Button type="submit" disabled={send.isPending || !text.trim()} aria-label={t("question.sendAnswer")} title={t("question.sendAnswer")} className="h-7 px-2">
          <SendHorizontalIcon aria-hidden className="size-3.5" />
        </Button>
      </form>
      {send.isError && <p role="alert" className="text-failed text-xs">{send.error.message}</p>}
    </div>
  );
}
