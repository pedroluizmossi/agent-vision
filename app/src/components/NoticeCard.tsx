// O aviso de uma conversa, de uma execução, de um job ou de um item: quem fala, o que aconteceu e, quando ele espera algo, a resposta ali
// mesmo, com as peças de **Aguardando você**. O clique no cartão é o atalho do mouse para o botão de abrir.
import { useEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Toast, ToastAction, ToastDescription, ToastTitle, toast } from "@ui-sdk/react/toast";
import type { AssistantAction, Task } from "@/api";
import { AnswerQuestion } from "@/components/AnswerQuestion";
import { AssistantRequestCard } from "@/components/AssistantRequestCard";
import { LiveQuestion } from "@/components/attention/AnswerRows";
import { Ago } from "@/components/LiveTime";
import { STATUS_COLOR, StatusDot } from "@/components/StatusBadge";
import { TaskFace } from "@/components/TaskFace";
import { useDecideAssistantAction } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { askedNow, conversationTarget, noticeSnippet, questionAside, type Notice } from "@/lib/notice";
import { openNotice } from "@/lib/notice-open";
import { UserSettingsContext } from "@/lib/settings-context";
import { loadUserSettings } from "@/lib/user-settings";

const CONTROLS = "button, a, input, textarea, label, [data-notice-answer]";

export function NoticeCard({ notice, close }: { notice: Notice; close: ReactNode }) {
  // Os avisos moram fora do shell, que é quem dá as preferências em vigor.
  const [settings] = useState(loadUserSettings);
  return (
    <UserSettingsContext value={settings}>
      {notice.task ? <TaskNotice notice={notice} task={notice.task} close={close} /> : <Card notice={notice} close={close} />}
    </UserSettingsContext>
  );
}

function TaskNotice({ notice, task: told, close }: { notice: Notice; task: Task; close: ReactNode }) {
  const { t } = useTranslation();
  const task = useTask(told.id).data ?? told;
  // A pergunta que o usuário abriu para responder não troca debaixo do clique quando chega outra.
  const [answering, setAnswering] = useState<{ number?: number | null } | null>(null);
  const { ask } = notice;
  const face = <TaskFace task={task} size="xs" metadata className="shrink-0" />;
  if (ask?.kind === "questions") {
    const now = askedNow(task, ask.numbers, answering?.number);
    // Já respondida: o aviso está saindo.
    if (!now) return <Card notice={notice} face={face} close={close} />;
    const { question, others } = now;
    const open = conversationTarget(task, question.number);
    const shown: Notice = { ...notice, aside: questionAside(question.number) ?? notice.aside, text: noticeSnippet(question.asked.question), open };
    return (
      <Card notice={shown} face={face} close={close} since
        more={others > 0 ? t("notify.otherQuestions", { count: others }) : undefined}
        // Sem opções, a resposta se escreve no campo da conversa.
        onAnswer={question.asked.options.length ? () => setAnswering({ number: question.number }) : undefined}
        openLabel={question.asked.options.length ? undefined : t("notify.answer")}
        answer={answering && <AnswerQuestion key={question.number ?? "end"} task={task} question={question} written={null} />} />
    );
  }
  const answer = ask?.kind === "permission" ? <LiveQuestion task={task} />
    : ask?.kind === "request" ? <RequestAnswer task={task} action={ask.action} onOpen={() => toast.dismiss(notice.id)} /> : null;
  return (
    <Card notice={notice} face={face} close={close} since={!!ask}
      onAnswer={answer ? () => setAnswering({}) : undefined} answer={answering && answer} />
  );
}

/** O pedido de um bot ou do Assistente, com o cartão da conversa dele. */
function RequestAnswer({ task, action, onOpen }: { task: Task; action: AssistantAction; onOpen: () => void }) {
  const decide = useDecideAssistantAction(task.id);
  return (
    <>
      <ul><AssistantRequestCard action={action} task={task} busy={decide.isPending} onReview={onOpen} onAnswer={(approve) => decide.mutate({ action, approve })} /></ul>
      {/* Quem ouve o erro é o aviso de `useDecideAssistantAction`. */}
      {decide.isError && <p className="text-failed text-xs break-words">{decide.error.message}</p>}
    </>
  );
}

function Card({ notice, face, close, since, more, answer, onAnswer, openLabel }: {
  notice: Notice;
  face?: ReactNode;
  close: ReactNode;
  /** Mostra há quanto tempo espera. */
  since?: boolean;
  more?: string;
  /** As respostas abertas, no lugar do texto. */
  answer?: ReactNode;
  onAnswer?: () => void;
  openLabel?: string;
}) {
  const { t } = useTranslation();
  const { id, title, aside, text, status, open, note, at } = notice;
  const answers = useRef<HTMLDivElement>(null);
  const answering = !!answer;
  // O botão que tinha o foco sumiu. O foco fica no grupo, e não na primeira opção: um Enter segurado a escolheria.
  useEffect(() => { if (answering) answers.current?.focus({ preventScroll: true }); }, [answering]);
  const go = () => { if (open) openNotice(open); };
  const click = (event: MouseEvent<HTMLElement>) => {
    if (!open || event.defaultPrevented || (event.target as Element).closest(CONTROLS) || window.getSelection()?.toString()) return;
    go();
    toast.dismiss(id);
  };
  return (
    <Toast onClick={click} className="flex-col flex-nowrap items-stretch gap-2 border-s-3 p-3 data-[openable]:cursor-pointer" data-openable={open ? "" : undefined}
      style={status && { borderInlineStartColor: STATUS_COLOR[status] }}>
      <div className="flex min-w-0 items-center gap-2">
        {face}
        <ToastTitle className="min-w-0 flex-initial truncate" title={title}>{title}</ToastTitle>
        <span className="text-muted-fg flex min-w-0 flex-1 items-center gap-1.5 text-xs">
          {status && <StatusDot status={status} small />}
          <span className="truncate">{aside}{since && <>{aside && " · "}<Ago iso={new Date(at).toISOString()} /></>}</span>
        </span>
        {close}
      </div>
      {answer
        ? <div ref={answers} data-notice-answer tabIndex={-1} role="group" aria-label={t("notify.answer")} className="flex max-h-[60dvh] cursor-auto flex-col gap-2 overflow-y-auto outline-none">{answer}</div>
        : <ToastDescription className={cx("order-none break-words", status === "waiting" ? "text-fg line-clamp-4 font-medium" : "line-clamp-3")}>{text}</ToastDescription>}
      {more && <p className="text-muted-fg text-xs">{more}</p>}
      {note && <p className="text-muted-fg border-line line-clamp-3 border-t pt-2 text-xs break-words">{note}</p>}
      {open && (
        <div className="flex flex-wrap gap-2">
          {onAnswer && !answer && <Button data-variant="solid" onClick={onAnswer} className="h-7 px-2.5 text-xs">{t("notify.answer")}</Button>}
          <ToastAction onAction={go} data-variant={openLabel ? "solid" : undefined} className="text-xs">{openLabel ?? t(`notify.open.${open.kind}`)}</ToastAction>
        </div>
      )}
    </Toast>
  );
}
