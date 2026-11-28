import { useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { ImagePlusIcon, ListPlusIcon, RotateCcwIcon, SendIcon, SlidersHorizontalIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { isTerminal, type Attachment, type Autonomy, type Task } from "@/api";
import { attachableFiles, useObjectUrl } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { useModels, useUnqueueMessage } from "@/lib/daemon";
import { changedOptions, effortChoices, type LastRequest, type TurnOptions } from "@/lib/task-chat";
import { api } from "@/api";

const AUTONOMIES: Autonomy[] = ["read_only", "edit", "full"];

/** Anexo no campo: enviando (só o arquivo local) ou já guardado no daemon. */
interface Pending {
  key: string;
  file: File;
  saved: Attachment | null;
}

/**
 * Campo para continuar a conversa. Com a tarefa rodando, a mensagem vai para a fila do daemon e sai
 * quando o turno acabar; parada, vai na hora, com as opções do turno (autonomia e modelo). O texto só
 * sai do campo quando o envio dá certo. ↑ e ↓ com o campo vazio (ou mostrando o histórico) percorrem os
 * pedidos anteriores. Imagens entram por colar, arrastar ou pelo botão.
 */
export function Composer({
  task,
  text,
  setText,
  inputRef,
  history,
  lastRequest,
  closed,
  onSend,
}: {
  task: Task;
  text: string;
  setText: (text: string) => void;
  inputRef?: React.Ref<HTMLTextAreaElement>;
  history: string[];
  lastRequest: LastRequest | null;
  closed: boolean;
  onSend: (text: string, attachments: Attachment[], options: TurnOptions) => Promise<unknown>;
}) {
  const { t } = useTranslation();
  const running = !isTerminal(task.status);
  const canContinue = task.session_id != null || running;
  const blocked = closed || !canContinue;
  const [pending, setPending] = useState<Pending[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [options, setOptions] = useState<TurnOptions>({});
  // Posição no histórico (-1: o texto digitado).
  const [historyAt, setHistoryAt] = useState(-1);
  const fileInput = useRef<HTMLInputElement>(null);
  const uploading = pending.some((p) => !p.saved);
  const ready = pending.flatMap((p) => (p.saved ? [p.saved] : []));
  const canSubmit = !blocked && !sending && !uploading && (text.trim() !== "" || ready.length > 0);

  const addFiles = (files: File[]) => {
    if (blocked || !files.length) return;
    setError(null);
    for (const file of files) {
      const key = `${file.name}:${file.size}:${Math.random()}`;
      setPending((list) => [...list, { key, file, saved: null }]);
      api.uploadAttachment(task.id, file).then(
        (saved) => setPending((list) => list.map((p) => (p.key === key ? { ...p, saved } : p))),
        (e: Error) => {
          setPending((list) => list.filter((p) => p.key !== key));
          setError(`${t("task.composer.uploadError")}: ${e.message}`);
        },
      );
    }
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
    const kept = pending;
    const turn = running ? {} : changedOptions(task, options);
    setText("");
    setPending([]);
    setHistoryAt(-1);
    void deliver(value, ready, turn, () => {
      // Volta o que foi digitado.
      setText(value);
      setPending(kept);
    }).then((sent) => {
      if (sent && !running) setOptions({});
    });
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    const field = e.currentTarget;
    const browsing = historyAt >= 0 && text === history[historyAt];
    if (!browsing && text !== "") return;
    if (e.key === "ArrowUp" && field.selectionStart === 0 && historyAt + 1 < history.length) {
      e.preventDefault();
      setHistoryAt(historyAt + 1);
      setText(history[historyAt + 1]);
    } else if (e.key === "ArrowDown" && browsing) {
      e.preventDefault();
      const next = historyAt - 1;
      setHistoryAt(next);
      setText(next >= 0 ? history[next] : "");
    }
  };

  const onPaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = attachableFiles(e.clipboardData?.files);
    if (!files.length) return;
    e.preventDefault();
    addFiles(files);
  };

  const onDrop = (e: DragEvent<HTMLFormElement>) => {
    const files = attachableFiles(e.dataTransfer?.files);
    if (!files.length) return;
    e.preventDefault();
    addFiles(files);
  };

  const failedTurn = !running && (task.status === "failed" || task.status === "cancelled");
  const placeholder = closed
    ? t("task.composer.worktreeClosed")
    : !canContinue
      ? t("task.composer.noSession")
      : running
        ? t("task.composer.queuePlaceholder")
        : t("task.composer.placeholder");

  return (
    <form
      className="border-line min-h-0 overflow-y-auto overscroll-y-contain border-t px-4 py-3 md:px-8"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
      onDragOver={(e) => {
        if (!blocked && e.dataTransfer?.types.includes("Files")) e.preventDefault();
      }}
      onDrop={onDrop}
    >
      <div className="mx-auto flex max-w-4xl flex-col gap-2">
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
        {pending.length > 0 && (
          <ul aria-label={t("task.composer.attachments")} className="flex flex-wrap gap-2">
            {pending.map((p) => (
              <PendingAttachment
                key={p.key}
                item={p}
                onRemove={() => setPending((list) => list.filter((other) => other.key !== p.key))}
              />
            ))}
          </ul>
        )}
        <div className="flex items-end gap-2">
          <Field className="flex-1" invalid={error != null}>
            <FieldLabel className="sr-only">{t("task.composer.label")}</FieldLabel>
            <Textarea
              ref={inputRef}
              autoResize
              submitShortcut="enter"
              value={text}
              onValueChange={(value) => {
                setText(value);
                if (historyAt >= 0 && value !== history[historyAt]) setHistoryAt(-1);
              }}
              onKeyDown={onKeyDown}
              onPaste={onPaste}
              disabled={blocked}
              placeholder={placeholder}
              className="max-h-48 min-h-10 w-full"
            />
            {error && <FieldError match>{error}</FieldError>}
          </Field>
          <input
            ref={fileInput}
            type="file"
            accept="image/png,image/jpeg,image/gif,image/webp"
            multiple
            hidden
            onChange={(e) => {
              addFiles(attachableFiles(e.currentTarget.files));
              e.currentTarget.value = "";
            }}
          />
          <Button
            aria-label={t("task.composer.attach")}
            title={t("task.composer.attach")}
            disabled={blocked}
            onClick={() => fileInput.current?.click()}
          >
            <ImagePlusIcon aria-hidden />
          </Button>
          {!running && !blocked && <TurnOptionsButton task={task} options={options} setOptions={setOptions} />}
          <Button
            type="submit"
            disabled={!canSubmit}
            aria-label={t(running ? "task.composer.queue" : "task.composer.send")}
            title={t(running ? "task.composer.queue" : "task.composer.send")}
            data-agent-confirm={t("task.composer.sendConfirm")}
          >
            {running ? <ListPlusIcon aria-hidden /> : <SendIcon aria-hidden />}
          </Button>
        </div>
      </div>
    </form>
  );
}

function PendingAttachment({ item, onRemove }: { item: Pending; onRemove: () => void }) {
  const { t } = useTranslation();
  const url = useObjectUrl(item.file);
  return (
    <li className={cx("border-line relative size-16 overflow-hidden rounded-md border", !item.saved && "opacity-60")}>
      {url && <img src={url} alt={item.file.name || t("task.composer.attachmentAlt")} className="size-full object-cover" />}
      {!item.saved && <span className="sr-only">{t("task.composer.uploading")}</span>}
      <button
        type="button"
        onClick={onRemove}
        aria-label={t("task.composer.removeAttachment", { name: item.file.name || t("task.composer.attachmentAlt") })}
        className="bg-bg/80 text-fg absolute top-0.5 right-0.5 rounded-pill p-0.5"
      >
        <XIcon aria-hidden className="size-3" />
      </button>
    </li>
  );
}

/** Autonomia, modelo e esforço deste turno em diante. Só aparecem com a tarefa parada (envio imediato). */
function TurnOptionsButton({ task, options, setOptions }: {
  task: Task;
  options: TurnOptions;
  setOptions: (options: TurnOptions) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  // O catálogo abre a CLI: só quando o usuário abre as opções.
  const models = useModels(task.agent, open);
  const changed = Object.keys(changedOptions(task, options)).length > 0;
  const autonomy = options.autonomy ?? task.autonomy;
  const model = options.model ?? task.model ?? "";
  const effort = options.effort ?? task.effort ?? "";
  const known = models.data ?? [];
  const target = model ? known.find((m) => m.id === model) : known.find((m) => m.default);
  const effortLabel = (id: string) => t(`delegate.effort.${id}`, { defaultValue: id });
  const defaultEffort = target?.default_effort ?? null;
  const effortItems = [
    { value: "", label: defaultEffort ? t("delegate.defaultEffortNamed", { name: effortLabel(defaultEffort) }) : t("delegate.defaultEffort") },
    ...effortChoices(known, model, effort).map((id) => ({ value: id, label: effortLabel(id) })),
  ];
  const chooseModel = (next: string) => {
    // O esforço só fica se o novo modelo também o aceitar.
    const keep = effort === "" || effortChoices(known, next, "").includes(effort);
    setOptions({ ...options, model: next, ...(keep ? {} : { effort: "" }) });
  };
  const modelItems = [
    { value: "", label: t("delegate.defaultModel") },
    ...known.map((m) => ({ value: m.id, label: m.name })),
    ...(model && !known.some((m) => m.id === model) ? [{ value: model, label: model }] : []),
  ];
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={<Button />}
        aria-label={t(changed ? "task.composer.optionsChanged" : "task.composer.options")}
        title={t(changed ? "task.composer.optionsChanged" : "task.composer.options")}
        className={cx(changed && "border-primary text-primary")}
      >
        <SlidersHorizontalIcon aria-hidden />
      </PopoverTrigger>
      <PopoverContent className="flex w-72 flex-col gap-3">
        <PopoverTitle className="text-sm font-medium">{t("task.composer.options")}</PopoverTitle>
        <p className="text-muted-fg text-xs">{t("task.composer.optionsHint")}</p>
        <Field>
          <FieldLabel>{t("delegate.autonomy")}</FieldLabel>
          <Select
            value={autonomy}
            onValueChange={(value) => typeof value === "string" && setOptions({ ...options, autonomy: value as Autonomy })}
            items={AUTONOMIES.map((a) => ({ value: a, label: t(`delegate.autonomy.${a}`) }))}
          >
            <SelectTrigger aria-label={t("delegate.autonomy")} className="justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {AUTONOMIES.map((a) => (
                <SelectItem key={a} value={a}>{t(`delegate.autonomy.${a}`)}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel>{t("delegate.model")}</FieldLabel>
          <Select
            value={model}
            onValueChange={(value) => typeof value === "string" && chooseModel(value)}
            items={modelItems}
          >
            <SelectTrigger aria-label={t("delegate.model")} className="justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {modelItems.map((item) => (
                <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel>{t("delegate.effort")}</FieldLabel>
          <Select
            value={effort}
            onValueChange={(value) => typeof value === "string" && setOptions({ ...options, effort: value })}
            items={effortItems}
          >
            <SelectTrigger aria-label={t("delegate.effort")} className="justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {effortItems.map((item) => (
                <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
      </PopoverContent>
    </Popover>
  );
}

/** Mensagens esperando o turno acabar, com o botão de tirar da fila. */
function QueueList({ task }: { task: Task }) {
  const { t } = useTranslation();
  const unqueue = useUnqueueMessage();
  const queue = task.queue ?? [];
  if (!queue.length) return null;
  const held = isTerminal(task.status) && task.status !== "completed";
  return (
    <section aria-label={t("task.queue.title", { count: queue.length })} className="flex flex-col gap-1.5">
      <h3 className="text-muted-fg text-xs font-medium">{t("task.queue.title", { count: queue.length })}</h3>
      {held && <p className="text-cancelled text-xs">{t("task.queue.held")}</p>}
      <ol className="flex flex-col gap-1">
        {queue.map((item) => (
          <li key={item.id} className="bg-muted flex items-center gap-2 rounded-md px-3 py-1.5 text-sm">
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
