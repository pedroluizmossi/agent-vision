import { useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { ImagePlusIcon, SlidersHorizontalIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { AgentKind, Attachment, Autonomy } from "@/api";
import { attachableFiles, useObjectUrl } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { useModels } from "@/lib/daemon";
import { changedOptions, effortChoices, type TurnOptions } from "@/lib/task-chat";

/**
 * Peças do campo de mensagem, usadas na conversa (`Composer`) e nas primeiras mensagens (novo chat e
 * bot de ajuda): imagens anexadas, histórico com ↑/↓ e as opções de autonomia, modelo e esforço.
 */

const AUTONOMIES: Autonomy[] = ["read_only", "edit", "full"];

/** Anexo no campo: enviando (só o arquivo local) ou já guardado no daemon. */
export interface PendingAttachment {
  key: string;
  file: File;
  saved: Attachment | null;
}

/**
 * Imagens do campo. `upload` guarda cada arquivo no daemon assim que ele entra (na tarefa, ou como
 * pendente antes de a tarefa existir); o envio só libera quando todos estiverem guardados.
 */
export function useAttachmentDraft(upload: (file: File) => Promise<Attachment>, disabled = false) {
  const { t } = useTranslation();
  const [pending, setPending] = useState<PendingAttachment[]>([]);
  const [error, setError] = useState<string | null>(null);

  const addFiles = (files: File[]) => {
    if (disabled || !files.length) return;
    setError(null);
    for (const file of files) {
      const key = `${file.name}:${file.size}:${Math.random()}`;
      setPending((list) => [...list, { key, file, saved: null }]);
      upload(file).then(
        (saved) => setPending((list) => list.map((p) => (p.key === key ? { ...p, saved } : p))),
        (e: Error) => {
          setPending((list) => list.filter((p) => p.key !== key));
          setError(`${t("task.composer.uploadError")}: ${e.message}`);
        },
      );
    }
  };

  return {
    pending,
    disabled,
    error,
    uploading: pending.some((p) => !p.saved),
    ready: pending.flatMap((p) => (p.saved ? [p.saved] : [])),
    addFiles,
    remove: (key: string) => setPending((list) => list.filter((p) => p.key !== key)),
    /** Esvazia o campo e devolve o que havia, para voltar se o envio falhar. */
    take: () => {
      const kept = pending;
      setPending([]);
      return kept;
    },
    restore: (list: PendingAttachment[]) => setPending(list),
    onPaste: (e: ClipboardEvent<HTMLTextAreaElement>) => {
      const files = attachableFiles(e.clipboardData?.files);
      if (!files.length) return;
      e.preventDefault();
      addFiles(files);
    },
    onDragOver: (e: DragEvent<HTMLElement>) => {
      if (!disabled && e.dataTransfer?.types.includes("Files")) e.preventDefault();
    },
    onDrop: (e: DragEvent<HTMLElement>) => {
      const files = attachableFiles(e.dataTransfer?.files);
      if (!files.length) return;
      e.preventDefault();
      addFiles(files);
    },
  };
}

export type AttachmentDraft = ReturnType<typeof useAttachmentDraft>;

/** As imagens do campo, com o botão de tirar cada uma. */
export function AttachmentStrip({ draft }: { draft: AttachmentDraft }) {
  const { t } = useTranslation();
  if (!draft.pending.length) return null;
  return (
    <ul aria-label={t("task.composer.attachments")} className="flex flex-wrap gap-2">
      {draft.pending.map((p) => <PendingThumb key={p.key} item={p} onRemove={() => draft.remove(p.key)} />)}
    </ul>
  );
}

function PendingThumb({ item, onRemove }: { item: PendingAttachment; onRemove: () => void }) {
  const { t } = useTranslation();
  const url = useObjectUrl(item.file);
  const name = item.file.name || t("task.composer.attachmentAlt");
  return (
    <li className={cx("border-line relative size-16 overflow-hidden rounded-md border", !item.saved && "opacity-60")}>
      {url && <img src={url} alt={name} className="size-full object-cover" />}
      {!item.saved && <span className="sr-only">{t("task.composer.uploading")}</span>}
      <button
        type="button"
        onClick={onRemove}
        aria-label={t("task.composer.removeAttachment", { name })}
        className="bg-bg/80 text-fg absolute top-0.5 right-0.5 rounded-pill p-0.5"
      >
        <XIcon aria-hidden className="size-3" />
      </button>
    </li>
  );
}

/** Botão **Anexar imagem**, com o seletor de arquivos escondido. */
export function AttachButton({ draft, className }: { draft: AttachmentDraft; className?: string }) {
  const { t } = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp"
        multiple
        hidden
        onChange={(e) => {
          draft.addFiles(attachableFiles(e.currentTarget.files));
          e.currentTarget.value = "";
        }}
      />
      <Button
        aria-label={t("task.composer.attach")}
        title={t("task.composer.attach")}
        disabled={draft.disabled}
        className={className}
        onClick={() => input.current?.click()}
      >
        <ImagePlusIcon aria-hidden />
      </Button>
    </>
  );
}

/**
 * ↑ com o campo vazio (ou mostrando o histórico) traz o pedido anterior; ↓ volta. `history` vai do
 * mais novo para o mais velho. Devolve o `onKeyDown` do campo, o `onChange` que sai do histórico ao
 * editar e o `reset` para depois do envio.
 */
export function useHistoryKeys(history: string[], text: string, setText: (text: string) => void) {
  // Posição no histórico (-1: o texto digitado).
  const [at, setAt] = useState(-1);
  return {
    onKeyDown: (e: KeyboardEvent<HTMLTextAreaElement>) => {
      if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
      const browsing = at >= 0 && text === history[at];
      if (!browsing && text !== "") return;
      if (e.key === "ArrowUp" && e.currentTarget.selectionStart === 0 && at + 1 < history.length) {
        e.preventDefault();
        setAt(at + 1);
        setText(history[at + 1]);
      } else if (e.key === "ArrowDown" && browsing) {
        e.preventDefault();
        setAt(at - 1);
        setText(at - 1 >= 0 ? history[at - 1] : "");
      }
    },
    onChange: (value: string) => {
      setText(value);
      if (at >= 0 && value !== history[at]) setAt(-1);
    },
    reset: () => setAt(-1),
  };
}

/** Valores em vigor: os da tarefa, ou os do envio (preset, padrão) numa conversa nova. */
export interface TurnBase {
  autonomy: Autonomy;
  model: string | null;
  effort: string | null;
}

/**
 * Autonomia, modelo e esforço do próximo envio. Os níveis de esforço seguem o modelo escolhido.
 * `agent` nulo (ainda não se sabe qual) deixa o botão desligado; `onOpen` avisa quando o usuário abre,
 * para quem só carrega o agent sob demanda.
 */
export function TurnOptionsButton({ agent, base, options, setOptions, showAutonomy = true, onOpen }: {
  agent: AgentKind | null;
  base: TurnBase;
  options: TurnOptions;
  setOptions: (options: TurnOptions) => void;
  showAutonomy?: boolean;
  onOpen?: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  // O catálogo abre a CLI: só quando o usuário abre as opções.
  const models = useModels(agent ?? "claude_code", open && agent != null);
  const changed = Object.keys(changedOptions(base, options)).length > 0;
  const autonomy = options.autonomy ?? base.autonomy;
  const model = options.model ?? base.model ?? "";
  const effort = options.effort ?? base.effort ?? "";
  const known = models.data ?? [];
  const modelItems = [
    { value: "", label: t("delegate.defaultModel") },
    ...known.map((m) => ({ value: m.id, label: m.name })),
    ...(model && !known.some((m) => m.id === model) ? [{ value: model, label: model }] : []),
  ];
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
  const label = t(changed ? "task.composer.optionsChanged" : "task.composer.options");
  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) onOpen?.();
      }}
    >
      <PopoverTrigger
        render={<Button />}
        aria-label={label}
        title={label}
        className={cx(changed && "border-primary text-primary")}
      >
        <SlidersHorizontalIcon aria-hidden />
      </PopoverTrigger>
      <PopoverContent className="flex w-72 flex-col gap-3">
        <PopoverTitle className="text-sm font-medium">{t("task.composer.options")}</PopoverTitle>
        <p className="text-muted-fg text-xs">{t("task.composer.optionsHint")}</p>
        {showAutonomy && (
          <OptionSelect
            label={t("delegate.autonomy")}
            value={autonomy}
            items={AUTONOMIES.map((a) => ({ value: a, label: t(`delegate.autonomy.${a}`) }))}
            onChange={(value) => setOptions({ ...options, autonomy: value as Autonomy })}
          />
        )}
        <OptionSelect label={t("delegate.model")} value={model} items={modelItems} onChange={chooseModel} disabled={agent == null} />
        <OptionSelect
          label={t("delegate.effort")}
          value={effort}
          items={effortItems}
          onChange={(value) => setOptions({ ...options, effort: value })}
          disabled={agent == null}
        />
      </PopoverContent>
    </Popover>
  );
}

function OptionSelect({ label, value, items, onChange, disabled }: {
  label: string;
  value: string;
  items: { value: string; label: string }[];
  onChange: (value: string) => void;
  disabled?: boolean;
}) {
  return (
    <Field disabled={disabled}>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value} onValueChange={(next) => typeof next === "string" && onChange(next)} items={items}>
        <SelectTrigger aria-label={label} className="justify-between">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
        </SelectContent>
      </Select>
    </Field>
  );
}
