import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ListPlusIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, isIdle, type Attachment, type Task } from "@/api";
import { useProjects, useUnqueueMessage } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { projectOf } from "@/lib/projects";
import { useFlip } from "@/lib/use-flip";
import { changedOptions, type LastRequest, type TurnOptions } from "@/lib/task-chat";
import {
  AttachButton,
  MESSAGE_FIELD,
  MessageBox,
  SendButton,
  TurnOptionsButton,
  useAttachmentDraft,
  useFileMention,
  useHistoryKeys,
} from "./ComposerParts";

/**
 * Campo para continuar a conversa. Com a tarefa rodando, a mensagem vai para a fila do daemon e sai
 * quando o turno acabar; parada, vai na hora, com as opções do turno (autonomia, modelo e esforço). O
 * texto só sai do campo quando o envio dá certo. ↑ e ↓ com o campo vazio (ou mostrando o histórico)
 * percorrem os pedidos anteriores. Arquivos (imagem, PDF, texto) entram por colar, arrastar ou pelo
 * botão; `@` (ou o botão **Arquivo**) cita um arquivo do projeto.
 */
export function Composer({
  task,
  columnWidth,
  text,
  setText,
  inputRef,
  history,
  lastRequest,
  closed,
  onSend,
}: {
  task: Task;
  columnWidth?: number;
  text: string;
  setText: (text: string) => void;
  inputRef?: React.Ref<HTMLTextAreaElement>;
  history: string[];
  lastRequest: LastRequest | null;
  closed: boolean;
  onSend: (text: string, attachments: Attachment[], options: TurnOptions) => Promise<unknown>;
}) {
  const { t } = useTranslation();
  const running = !isIdle(task.status);
  const canContinue = task.session_id != null || running;
  const blocked = closed || !canContinue;
  const draft = useAttachmentDraft((file) => api.uploadAttachment(task.id, file), blocked);
  const keys = useHistoryKeys(history, text, setText);
  const project = projectOf(task.cwd, useProjects().data ?? []);
  const mention = useFileMention(project?.id, text, setText, inputRef);
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [options, setOptions] = useState<TurnOptions>({});
  const canSubmit = !blocked && !sending && !draft.uploading && (text.trim() !== "" || draft.ready.length > 0);

  const deliver = async (value: string, attachments: Attachment[], turn: TurnOptions, restore: () => void) => {
    setSending(true);
    setError(null);
    try {
      await onSend(value, attachments, turn);
      return true;
    } catch (e) {
      restore();
      setError((e as Error).message);
      return false;
    } finally {
      setSending(false);
    }
  };

  const submit = () => {
    if (!canSubmit) return;
    const value = text.trim();
    const ready = draft.ready;
    const turn = running ? {} : changedOptions(task, options);
    const kept = draft.take();
    setText("");
    keys.reset();
    void deliver(value, ready, turn, () => {
      // Volta o que foi digitado.
      setText(value);
      draft.restore(kept);
    }).then((sent) => {
      if (sent && !running) setOptions({});
    });
  };

  const failedTurn = !running && (task.status === "failed" || task.status === "cancelled");
  const placeholder = closed
    ? t("task.composer.worktreeClosed")
    : !canContinue
      ? t("task.composer.noSession")
      : running
        ? t("task.composer.queuePlaceholder")
        : t("task.composer.placeholder");
  const shownError = error ?? draft.error;

  return (
    <form
      className={cx("min-h-0 max-w-full overflow-y-auto overscroll-y-contain pt-2 pb-3", columnWidth == null && "px-4 md:px-8")}
      style={{ width: columnWidth }}
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      <div className={cx("mx-auto flex max-w-4xl flex-col gap-2", columnWidth != null && "px-4 md:px-8")}>
        <QueueList task={task} />
        {failedTurn && lastRequest && canContinue && !closed && (
          <div>
            <Button
              className="text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 text-xs shadow-none"
              disabled={sending}
              onClick={() => void deliver(lastRequest.text, lastRequest.attachments, {}, () => {})}
            >
              <RotateCcwIcon aria-hidden className="size-3.5" /> {t("task.composer.retry")}
            </Button>
          </div>
        )}
        <MessageBox
          draft={draft}
          label={t("task.composer.label")}
          error={shownError}
          start={
            <>
              <AttachButton draft={draft} />
              {!blocked && mention.picker}
            </>
          }
          end={
            <>
              {!running && !blocked && (
                <TurnOptionsButton agent={task.agent} base={task} options={options} setOptions={setOptions} />
              )}
              <SendButton
                disabled={!canSubmit}
                label={t(running ? "task.composer.queue" : "task.composer.send")}
                title={t(running ? "task.composer.queue" : "task.composer.sendHint")}
                confirm={t("task.composer.sendConfirm")}
                icon={running ? <ListPlusIcon aria-hidden className="size-4" /> : undefined}
              />
            </>
          }
        >
          <Textarea
            ref={mention.ref}
            autoResize
            submitShortcut="enter"
            value={text}
            onValueChange={(value) => {
              mention.detect(value);
              keys.onChange(value);
            }}
            onBlur={mention.onBlur}
            onKeyDown={keys.onKeyDown}
            onPaste={draft.onPaste}
            disabled={blocked}
            placeholder={placeholder}
            className={MESSAGE_FIELD}
          />
        </MessageBox>
      </div>
    </form>
  );
}

/** Mensagens esperando o turno acabar, com o botão de tirar da fila. */
function QueueList({ task }: { task: Task }) {
  const { t } = useTranslation();
  const unqueue = useUnqueueMessage();
  const flip = useFlip<HTMLOListElement>();
  const queue = task.queue ?? [];
  if (!queue.length) return null;
  const held = task.status === "failed" || task.status === "cancelled";
  return (
    <section aria-label={t("task.queue.title", { count: queue.length })} className="flex flex-col gap-1.5">
      <h3 className="text-muted-fg text-xs font-medium">{t("task.queue.title", { count: queue.length })}</h3>
      {held && <p className="text-cancelled text-xs">{t("task.queue.held")}</p>}
      <ol ref={flip} className="flex flex-col gap-1">
        {queue.map((item) => (
          <li key={item.id} data-flip-id={item.id} className="bg-muted flex items-center gap-2 rounded-md px-3 py-1.5 text-sm">
            <span className="min-w-0 flex-1 truncate" title={item.text}>{item.text}</span>
            {!!item.attachments?.length && (
              <span className="text-muted-fg shrink-0 text-xs">{t("task.queue.attachments", { count: item.attachments.length })}</span>
            )}
            <Button
              className="text-muted-fg h-auto shrink-0 border-transparent bg-transparent p-0.5 shadow-none"
              aria-label={t("task.queue.remove")}
              title={t("task.queue.remove")}
              disabled={unqueue.isPending}
              onClick={() => unqueue.mutate({ id: task.id, item: item.id })}
            >
              <XIcon aria-hidden className="size-3.5" />
            </Button>
          </li>
        ))}
      </ol>
    </section>
  );
}
