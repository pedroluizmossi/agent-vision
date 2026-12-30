import type { Task } from "@/api";
import { AnswerQuestion } from "@/components/AnswerQuestion";
import { LiveQuestion } from "@/components/attention/AnswerRows";
import { waitsForYou } from "@/components/WaitReason";
import { questionsForUser } from "@/lib/asked-question";

/** Se há o que responder sem abrir a conversa. */
export const canAnswer = (task: Task) => waitsForYou(task) || questionsForUser(task).length > 0;

/** O que responder: o pedido em aberto no meio do turno e as perguntas que o agent registrou. */
export function Answers({ task }: { task: Task }) {
  return (
    <>
      {waitsForYou(task) && <LiveQuestion task={task} />}
      {questionsForUser(task).map((question) => <AnswerQuestion key={question.number ?? "end"} task={task} question={question} />)}
    </>
  );
}
