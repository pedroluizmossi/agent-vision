import { useMemo, useState } from "react";
import type { UIMessage } from "@tanstack/ai";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { XIcon } from "lucide-react";
import { isIdle, type RemoteTask, type TaskEvent } from "@/api";
import { answeredByField, optionAnswer, questionsForUser, type AnswerChoice } from "@/lib/asked-question";
import { useRemoteAction } from "@/lib/daemon";
import { queuedThere, remoteBlock, remoteRunning, taskOf } from "@/lib/remote-tasks";
import { useTaskDraft } from "@/lib/task-workspace";
import { openPermission } from "@/lib/transcript";
import { AnswerOptions, AnswerQuestion } from "@/components/AnswerQuestion";
import { MESSAGE_FIELD, MessageBox, SendButton, useAttachmentDraft, useHistoryKeys } from "@/components/ComposerParts";
import { PermissionCard } from "@/components/PermissionCard";
import { RemotePending } from "./RemotePending";
import { RemoteQueue } from "./RemoteQueue";

const noUpload = () => Promise.reject(new Error("sem anexos"));

/**
 * O campo da conversa de outra máquina: mensagem, respostas e pedidos de permissão. Não há anexos, comandos, bots nem troca de modelo,
 * que dependem de arquivos e CLIs que só ela tem. A mensagem espera a máquina se ela estiver fora do ar; a permissão, não.
 */
export function RemoteComposer({ remote, events, messages, history, onSent }: { remote: RemoteTask; events: readonly TaskEvent[]; messages: ReadonlyArray<UIMessage>; history: string[]; onSent: () => void }) {
  const { t } = useTranslation();
  const task = taskOf(remote);
  const { text, setText } = useTaskDraft(task);
  const act = useRemoteAction(remote.id);
  const draft = useAttachmentDraft(noUpload, true);
  const keys = useHistoryKeys(history, text, setText);
  const [error, setError] = useState<string | null>(null);
  const [choice, setChoice] = useState<AnswerChoice>({});
  const blocked = remoteBlock(remote, "message");
  const running = !isIdle(task.status);
  const permission = useMemo(() => (remoteRunning(remote) || task.status === "running" ? openPermission(messages) : null), [remote, task.status, messages]);
  const questions = blocked ? [] : questionsForUser(task);
  // A resposta que já saiu daqui e espera a máquina não é pedida de novo.
  const answered = new Set(remote.pending.flatMap(({ action, error }) => (action.type === "answer" && !error ? [action.number] : [])));
  const open = questions.filter((q) => q.number == null || !answered.has(q.number));
  const ending = open.find((q) => q.number == null)?.asked;
  const target = answeredByField(open, choice);
  const why = blocked && t(blocked, { machine: remote.machine_name });

  const send = async (value: string, restore?: () => void) => {
    setError(null);
    try {
      await act.mutateAsync(restore && target ? { type: "answer", number: target.number, text: value } : { type: "message", text: value });
      onSent();
    } catch (e) {
      restore?.();
      setError((e as Error).message);
    }
  };
  const submit = () => {
    const value = text.trim();
    if (!value || blocked || act.isPending) return;
    setText("");
    keys.reset();
    void send(value, () => setText(value));
  };
  const queue = useMemo(() => queuedThere(remote, events), [remote, events]);
  const permissionBlock = permission && remoteBlock(remote, "permission");

  return (
    <form data-scope="conversation" className="flex min-h-0 max-w-full flex-col overflow-y-auto overscroll-y-contain px-4 pt-2 pb-3 md:px-8"
      onSubmit={(e) => { e.preventDefault(); submit(); }}>
      <div className="mx-auto flex min-h-0 w-full max-w-4xl flex-col gap-2 *:shrink-0">
        <RemoteQueue machine={remote.machine_name} queue={queue} />
        <RemotePending remote={remote} />
        {open.filter((q) => q.number != null).map((question) => (
          <section key={question.number} aria-label={t("question.registered", { number: question.number })}
            className={question.number === target?.number ? "border-waiting/50 rounded-md border p-2" : "border-line rounded-md border p-2"}>
            <AnswerQuestion task={task} question={question} written={question.number === target?.number ? null : (
              <Button className="text-muted-fg h-auto self-start border-transparent bg-transparent px-0 py-0 text-xs underline shadow-none"
                onClick={() => setChoice({ number: question.number! })}>{t("question.answerInField")}</Button>
            )} />
          </section>
        ))}
        {ending && !running && <AnswerOptions asked={ending} disabled={act.isPending} onAnswer={(option) => void send(optionAnswer(option))} />}
        {permission && (permissionBlock
          ? <p role="status" className="text-waiting text-sm">{t("remote.permissionBlocked", { tool: permission.tool })} {t(permissionBlock, { machine: remote.machine_name })}</p>
          : <PermissionCard key={permission.requestId} entry={permission} taskId={remote.id} docked />)}
        {(!permission || permissionBlock) && (
          <MessageBox draft={draft} label={t("task.composer.label")} error={error} text={text}
            end={<SendButton disabled={!!blocked || act.isPending || !text.trim()} label={t("task.composer.send")} confirm={t("remote.sendConfirm", { machine: remote.machine_name })} />}>
            {target && (
              <div className="text-muted-fg flex min-w-0 items-center gap-1.5 px-3 pt-2 text-xs">
                <span className="text-waiting shrink-0 font-medium">{t("question.answering", { number: target.number })}</span>
                <span className="min-w-0 flex-1 truncate" title={target.asked.question}>{target.asked.question}</span>
                <Button className="text-muted-fg h-auto shrink-0 border-transparent bg-transparent p-0.5 shadow-none" aria-label={t("question.notAnswer")} title={t("question.notAnswer")}
                  onClick={() => setChoice({ aside: Math.max(...open.map((q) => q.number ?? 0)) })}>
                  <XIcon aria-hidden className="size-3.5" />
                </Button>
              </div>
            )}
            <Textarea autoResize submitShortcut="enter" value={text} disabled={!!blocked} onKeyDown={keys.onKeyDown}
              onValueChange={keys.onChange}
              placeholder={why ? undefined : remote.online ? t(running ? "remote.placeholderRunning" : "remote.placeholder") : t("remote.placeholderOffline", { machine: remote.machine_name })}
              className={MESSAGE_FIELD} />
          </MessageBox>
        )}
        {why && <p className="text-muted-fg text-xs">{why}</p>}
      </div>
    </form>
  );
}
