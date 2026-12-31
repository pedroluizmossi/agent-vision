import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { SendHorizontalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import type { Task } from "@/api";
import { KeepBox, NOT_KEPT, type Keep } from "@/components/rules/KeepBox";
import { optionAnswer, type AskedQuestion, type UserQuestion } from "@/lib/asked-question";
import { cx } from "@/lib/cx";
import { useAnswerQuestion } from "@/lib/daemon";
import { useKeepRule } from "@/lib/rules";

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

/** Responder a uma pergunta de uma tarefa: o texto, as opções e um campo para outra resposta. */
export function AnswerQuestion({ task, question: { number, asked, reason, rule }, written, keep, onKeep }: {
  task: Pick<Task, "id" | "cwd" | "origin_dir" | "worktree">;
  question: UserQuestion;
  /** No lugar do campo do cartão: na conversa, a resposta se escreve no campo dela. */
  written?: ReactNode;
  /** A caixa "Valer sempre" de quem também responde por fora do cartão (o campo da conversa); sem isso, o cartão cuida. */
  keep?: Keep;
  onKeep?: (next: Keep) => void;
}) {
  const { t } = useTranslation();
  const send = useAnswerQuestion();
  const keepRule = useKeepRule();
  const [text, setText] = useState("");
  const [own, setOwn] = useState(NOT_KEPT);
  const [saving, setSaving] = useState(false);
  const kept = keep ?? own;
  const setKept = onKeep ?? setOwn;
  const busy = send.isPending || saving;
  const answer = async (value: string, option?: AskedQuestion["options"][number]) => {
    if (!value.trim() || busy) return;
    if (rule && kept.on) {
      setSaving(true);
      // Guardada, a caixa desmarca: reenviar depois de uma falha não a guarda duas vezes.
      if (await keepRule({ text: rule, owner: kept.owner, said: option?.label ?? value, taskId: task.id })) setKept(NOT_KEPT);
      setSaving(false);
    }
    send.mutate({ id: task.id, number, option: option?.letter, text: value.trim() });
  };
  return (
    <div className="flex flex-col gap-1.5">
      <p className="text-fg line-clamp-4 text-sm break-words">{asked.question}</p>
      {number != null && asked.details && <p className="text-muted-fg line-clamp-4 text-xs break-words whitespace-pre-line">{asked.details}</p>}
      <AnswerOptions asked={asked} disabled={busy} onAnswer={(option) => void answer(optionAnswer(option), option)} />
      {reason && <p className="text-muted-fg text-xs break-words">{t("question.reason", { reason })}</p>}
      {rule && <KeepBox rule={rule} value={kept} onChange={setKept} task={task} disabled={busy} />}
      {written !== undefined ? written : <form className="flex items-center gap-1" onSubmit={(e) => { e.preventDefault(); void answer(text); }}>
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
      {send.isError && <p role="alert" className="text-failed text-xs">{send.error.message}</p>}
    </div>
  );
}
