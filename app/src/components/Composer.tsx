import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ListPlusIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { AGENT_LABEL, api, isIdle, type Attachment, type Autonomy, type Task } from "@/api";
import { askBlock } from "@/lib/autonomy";
import { useClaudeAccounts, useLiveLimits, useModels, useProjects, useUnqueueMessage } from "@/lib/daemon";
import { modelSwitchRereads, taskCacheTtl } from "@/lib/prompt-cache";
import { useWarmOnTyping } from "@/lib/warm";
import { cx } from "@/lib/cx";
import { basename, count } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { useFlip } from "@/lib/use-flip";
import { answeredAsChosen, changedOptions, type LastRequest, type TurnOptions } from "@/lib/task-chat";
import { ComposerLine, LineAutonomy } from "./ComposerLine";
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
 * quando o turno acabar; parada, vai na hora, com as opções do turno (modelo e esforço no botão, autonomia na linha). O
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
  const warm = useWarmOnTyping(task, !blocked);
  const accounts = useClaudeAccounts(task.agent === "claude_code").data?.accounts;
  // A troca de modelo que relê a conversa sem cache espera a confirmação aqui (ADR 0028, fase 3).
  const [rereading, setRereading] = useState<TurnOptions | null>(null);
  const chooseOptions = (next: TurnOptions) => {
    const model = next.model;
    const switching = model !== undefined && model !== (options.model ?? task.model ?? "");
    if (switching && modelSwitchRereads(task, model, taskCacheTtl(task, accounts), Date.now())) setRereading(next);
    else setOptions(next);
  };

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
                <TurnOptionsButton agent={task.agent} base={task} options={options} setOptions={chooseOptions} />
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
              if (value.trim()) warm();
            }}
            onBlur={mention.onBlur}
            onKeyDown={keys.onKeyDown}
            onPaste={draft.onPaste}
            disabled={blocked}
            placeholder={placeholder}
            className={MESSAGE_FIELD}
          />
        </MessageBox>
        <ConversationLine
          task={task}
          folder={project?.name ?? basename(task.cwd)}
          autonomy={running ? task.autonomy : options.autonomy ?? task.autonomy}
          onAutonomy={running || blocked ? undefined : (autonomy) => setOptions({ ...options, autonomy })}
        />
      </div>
      <ModelSwitchConfirm
        open={rereading != null}
        onClose={(confirmed) => {
          if (confirmed && rereading) setOptions(rereading);
          setRereading(null);
        }}
      />
    </form>
  );
}

/** Trocar de modelo com o cache quente: a próxima resposta relê a conversa inteira, mais lenta e mais cara. */
function ModelSwitchConfirm({ open, onClose }: { open: boolean; onClose: (confirmed: boolean) => void }) {
  const { t } = useTranslation();
  return (
    <AlertDialog open={open} onOpenChange={(next, details) => {
      if (!next) onClose(details.returnValue === "confirm");
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("task.composer.modelSwitch.title")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("task.composer.modelSwitch.description")}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.composer.modelSwitch.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" data-variant="solid">{t("task.composer.modelSwitch.confirm")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/**
 * O que vale na conversa: agent e pasta (fixos), autonomia do próximo envio e quanto da janela está
 * ocupada (sem o tamanho dela, só os tokens). O modelo que respondeu só aparece se não for o escolhido.
 */
function ConversationLine({ task, folder, autonomy, onAutonomy }: {
  task: Task;
  folder: string;
  autonomy: Autonomy;
  onAutonomy?: (value: Autonomy) => void;
}) {
  const { t } = useTranslation();
  const known = useModels(task.agent, false).data ?? [];
  const liveSessions = useLiveLimits(task.agent === "claude_code").sessions;
  const askBlocked = askBlock({ agent: task.agent, subtask: task.parent_id != null, terminal: task.terminal != null, liveSessions });
  const { used, window } = task.context ?? {};
  const percent = used != null && window ? Math.min(100, Math.round((used / window) * 100)) : null;
  const context = used == null ? null : percent == null
    ? t("task.context.tokens", { used: count(used) })
    : t("task.context.window", { percent: count(percent), used: count(used), window: count(window!) });
  const answered = task.model_used && !answeredAsChosen(known, task.model ?? null, task.model_used)
    ? known.find((m) => m.id === task.model_used)?.name ?? task.model_used
    : null;
  return (
    <ComposerLine>
      <span>{AGENT_LABEL[task.agent]}</span>
      <span className="max-w-64 min-w-0 truncate" title={task.cwd}>{folder}</span>
      <LineAutonomy value={autonomy} changed={autonomy !== task.autonomy} onChange={onAutonomy} askBlocked={askBlocked} />
      {answered && <span title={t("task.context.modelHint")}>{t("task.context.answered", { model: answered })}</span>}
      {context && <span className={cx(percent != null && percent >= 80 && "text-failed")}>{context}</span>}
    </ComposerLine>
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
