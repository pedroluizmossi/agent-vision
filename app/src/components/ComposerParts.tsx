import { useRef, useState, type ClipboardEvent, type DragEvent, type FocusEvent, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { ArrowUpIcon, ChevronDownIcon, ChevronRightIcon, FileTextIcon, PaperclipIcon, XIcon } from "lucide-react";
import { Field, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Button } from "@ui-sdk/react/button";
import {
  Menu,
  MenuContent,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@ui-sdk/react/menu";
import type { AgentKind, Attachment, Autonomy } from "@/api";
import { attachableFiles, isImage, useObjectUrl } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { useModels } from "@/lib/daemon";
import { insertReference, typedMention } from "@/lib/file-match";
import { changedOptions, effortChoices, type TurnOptions } from "@/lib/task-chat";
import { FileReferencePicker } from "./FileReferencePicker";

/**
 * Peças do campo de mensagem, usadas na conversa (`Composer`) e nas primeiras mensagens (novo chat e
 * bot de ajuda): arquivos anexados, `@` dos arquivos do projeto, histórico com ↑/↓ e as opções de
 * autonomia, modelo e esforço.
 */

const AUTONOMIES: Autonomy[] = ["read_only", "edit", "full"];

/** Anexo no campo: enviando (só o arquivo local) ou já guardado no daemon. */
export interface PendingAttachment {
  key: string;
  file: File;
  saved: Attachment | null;
}

/**
 * Arquivos do campo (imagem, PDF, texto). `upload` guarda cada arquivo no daemon assim que ele entra (na tarefa, ou como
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

/** Os arquivos do campo, com o botão de tirar cada um. */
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
  const image = isImage(item.file.type);
  const url = useObjectUrl(image ? item.file : null);
  const name = item.file.name || t("task.composer.attachmentAlt");
  return (
    <li
      className={cx(
        "border-line relative overflow-hidden rounded-md border",
        image ? "size-16" : "flex h-16 max-w-56 items-center gap-2 px-3 pe-7",
        !item.saved && "opacity-60",
      )}
      title={name}
    >
      {image ? (
        url && <img src={url} alt={name} className="size-full object-cover" />
      ) : (
        <>
          <FileTextIcon aria-hidden className="text-muted-fg size-5 shrink-0" />
          <span className="min-w-0 truncate text-xs">{name}</span>
        </>
      )}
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

/** Botão **Anexar arquivo**, com o seletor de arquivos escondido. */
export function AttachButton({ draft, className, children }: {
  draft: AttachmentDraft;
  className?: string;
  /** Rótulo visível; com ele, o botão fica com as classes de quem o usa. */
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <input
        ref={input}
        type="file"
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
        className={children ? className : cx(TOOL_BUTTON, className)}
        onClick={() => input.current?.click()}
      >
        <PaperclipIcon aria-hidden className={children ? "size-3.5" : "size-4"} />
        {children && <span>{children}</span>}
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

/**
 * O texto dentro da caixa de mensagem: sem borda nem fundo próprios (a borda é da caixa) e sem o
 * contorno grosso de foco do tema (`outline` de 4px em `:focus-visible`, que num campo de texto aparece
 * até no clique).
 */
export const MESSAGE_FIELD =
  "max-h-48 min-h-10 w-full resize-none border-0 bg-transparent px-3 pt-2.5 pb-1 shadow-none focus-visible:outline-none";

/** Botão de ícone da faixa de ferramentas da caixa (anexar, `@`). */
export const TOOL_BUTTON = "text-muted-fg hover:text-fg size-8 shrink-0 border-transparent bg-transparent p-0 shadow-none";

/**
 * Caixa de mensagem dos apps de chat: uma borda só, com os arquivos anexados no alto, o texto no meio e,
 * embaixo, a faixa de ferramentas (`start`: anexar, `@`) e de ações (`end`: modelo, enviar). A borda
 * escurece quando algo dentro dela tem foco.
 */
export function MessageBox({ draft, label, error, start, end, children }: {
  draft: AttachmentDraft;
  label: string;
  error: string | null;
  start?: ReactNode;
  end?: ReactNode;
  children: ReactNode;
}) {
  return (
    <Field invalid={error != null} className="flex flex-col gap-1">
      <FieldLabel className="sr-only">{label}</FieldLabel>
      <div className="border-line bg-bg focus-within:border-muted-fg flex flex-col rounded-lg border transition-colors">
        {draft.pending.length > 0 && (
          <div className="px-3 pt-2.5">
            <AttachmentStrip draft={draft} />
          </div>
        )}
        {children}
        <div className="flex items-center gap-0.5 px-1.5 pb-1.5">
          {start}
          <div className="ms-auto flex min-w-0 items-center gap-1">{end}</div>
        </div>
      </div>
      {error && <FieldError match>{error}</FieldError>}
    </Field>
  );
}

/** Enviar: botão redondo na cor de destaque, que só acende quando há o que mandar. */
export function SendButton({ label, title, disabled, icon, confirm }: {
  label: string;
  title?: string;
  disabled: boolean;
  icon?: ReactNode;
  /** Pedido de confirmação para agents que usam a tela (`data-agent-confirm`). */
  confirm?: string;
}) {
  return (
    <Button
      type="submit"
      disabled={disabled}
      aria-label={label}
      title={title ?? label}
      data-agent-confirm={confirm}
      className="bg-primary text-primary-fg border-primary rounded-pill size-8 shrink-0 p-0 disabled:opacity-40"
    >
      {icon ?? <ArrowUpIcon aria-hidden className="size-4" />}
    </Button>
  );
}

/** Valores em vigor: os da tarefa, ou os do envio (preset, padrão) numa conversa nova. */
export interface TurnBase {
  autonomy: Autonomy;
  model: string | null;
  effort: string | null;
}

/**
 * Modelo, esforço e autonomia do próximo envio, como nos apps de chat (Claude, ChatGPT, Gemini): um
 * botão ao lado do enviar mostra o que vale ("Sonnet 5.5 · Alto") e abre um menu com os modelos e os
 * submenus de esforço e autonomia. Os níveis de esforço seguem o modelo escolhido e o padrão de cada
 * um vem marcado. Escolha diferente da tarefa deixa o botão destacado. `agent` nulo (ainda não se sabe
 * qual) desliga o botão; `onOpen` avisa quando o usuário abre, para quem só carrega o agent sob demanda.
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
  // O catálogo abre a CLI: só quando o usuário abre o menu (depois fica no cache e dá nome ao botão).
  const models = useModels(agent ?? "claude_code", open && agent != null);
  const known = agent ? (models.data ?? []) : [];
  const changed = Object.keys(changedOptions(base, options)).length > 0;
  const autonomy = options.autonomy ?? base.autonomy;
  const model = options.model ?? base.model ?? "";
  const effort = options.effort ?? base.effort ?? "";
  const defaultModel = known.find((m) => m.default);
  const target = model ? known.find((m) => m.id === model) : defaultModel;
  const effortLabel = (id: string) => t(`delegate.effort.${id}`, { defaultValue: id });
  const defaultEffort = target?.default_effort ?? null;
  const efforts = effortChoices(known, model, effort);
  const modelName = model ? (known.find((m) => m.id === model)?.name ?? model) : (defaultModel?.name ?? t("task.composer.defaultModelShort"));
  const summary = effort ? `${modelName} · ${effortLabel(effort)}` : modelName;
  const chooseModel = (next: string) => {
    // O esforço só fica se o novo modelo também o aceitar.
    const keep = effort === "" || effortChoices(known, next, "").includes(effort);
    setOptions({ ...options, model: next, ...(keep ? {} : { effort: "" }) });
  };
  const modelItems = [
    { value: "", label: defaultModel ? t("delegate.defaultModelNamed", { name: defaultModel.name }) : t("delegate.defaultModel") },
    ...known.map((m) => ({ value: m.id, label: m.name })),
    ...(model && !known.some((m) => m.id === model) ? [{ value: model, label: model }] : []),
  ];
  const effortItems = [
    { value: "", label: defaultEffort ? t("delegate.defaultEffortNamed", { name: effortLabel(defaultEffort) }) : t("delegate.defaultEffort") },
    ...efforts.map((id) => ({ value: id, label: effortLabel(id) })),
  ];

  return (
    <Menu
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) onOpen?.();
      }}
    >
      <MenuTrigger
        render={<Button />}
        // Sem agent e sem `onOpen` não há o que mostrar; com `onOpen`, abrir é o que carrega o agent.
        disabled={agent == null && !onOpen}
        aria-label={t(changed ? "task.composer.optionsChangedNamed" : "task.composer.optionsNamed", { summary })}
        title={t(changed ? "task.composer.optionsChangedNamed" : "task.composer.optionsNamed", { summary })}
        className={cx(
          "h-8 max-w-56 gap-1 border-transparent bg-transparent px-2 text-xs shadow-none",
          changed ? "text-primary" : "text-muted-fg hover:text-fg",
        )}
      >
        <span className="min-w-0 truncate">{summary}</span>
        <ChevronDownIcon aria-hidden className="size-3.5 shrink-0" />
      </MenuTrigger>
      <MenuContent className="min-w-64">
        <MenuRadioGroup value={model} onValueChange={(value) => typeof value === "string" && chooseModel(value)}>
          <MenuGroupLabel className="text-muted-fg text-xs">{t("delegate.model")}</MenuGroupLabel>
          {modelItems.map((item) => (
            <MenuRadioItem key={item.value || "default"} value={item.value}>
              <MenuItemIndicator />
              {item.label}
            </MenuRadioItem>
          ))}
          {(agent == null || models.isFetching) && !known.length && (
            <MenuItem disabled value="loading">{t("delegate.loadingModels")}</MenuItem>
          )}
        </MenuRadioGroup>
        <MenuSeparator />
        <MenuSub>
          <MenuSubTrigger>
            <span className="flex-1">{t("delegate.effort")}</span>
            <span className="text-muted-fg text-xs">{effort ? effortLabel(effort) : t("task.composer.defaultModelShort")}</span>
            <ChevronRightIcon aria-hidden className="size-3.5" />
          </MenuSubTrigger>
          <MenuSubContent className="min-w-52">
            <MenuRadioGroup value={effort} onValueChange={(value) => typeof value === "string" && setOptions({ ...options, effort: value })}>
              {effortItems.map((item) => (
                <MenuRadioItem key={item.value || "default"} value={item.value}>
                  <MenuItemIndicator />
                  {item.label}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuSubContent>
        </MenuSub>
        {showAutonomy && (
          <MenuSub>
            <MenuSubTrigger>
              <span className="flex-1">{t("delegate.autonomy")}</span>
              <span className="text-muted-fg text-xs">{t(`delegate.autonomy.${autonomy}`)}</span>
              <ChevronRightIcon aria-hidden className="size-3.5" />
            </MenuSubTrigger>
            <MenuSubContent className="min-w-52">
              <MenuRadioGroup value={autonomy} onValueChange={(value) => typeof value === "string" && setOptions({ ...options, autonomy: value as Autonomy })}>
                {AUTONOMIES.map((a) => (
                  <MenuRadioItem key={a} value={a}>
                    <MenuItemIndicator />
                    {t(`delegate.autonomy.${a}`)}
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            </MenuSubContent>
          </MenuSub>
        )}
        <MenuSeparator />
        <p className="text-muted-fg px-2 py-1 text-xs">{t("task.composer.optionsHint")}</p>
      </MenuContent>
    </Menu>
  );
}

/**
 * `@arquivo` do projeto, como no Delegar: o seletor abre pelo botão ou ao digitar `@` e põe `@caminho`
 * no texto. Sem projeto (pasta fora dos cadastrados), o botão fica desligado. `field` é o `ref` do campo
 * (junto com o de quem usa o campo, se houver); `detect` vai no `onValueChange`, antes de trocar o texto.
 */
export function useFileMention(projectId: string | undefined, text: string, setText: (text: string) => void, outer?: Ref<HTMLTextAreaElement>) {
  const field = useRef<HTMLTextAreaElement | null>(null);
  const [open, setOpen] = useState(false);
  // Posição do `@` digitado; `null` quando o seletor abriu pelo botão (insere no cursor).
  const [mention, setMention] = useState<number | null>(null);
  const caret = useRef(0);
  return {
    ref: (el: HTMLTextAreaElement | null) => {
      field.current = el;
      if (typeof outer === "function") outer(el);
      else if (outer) (outer as { current: HTMLTextAreaElement | null }).current = el;
    },
    detect: (value: string) => {
      const at = projectId ? typedMention(text, value) : null;
      if (at != null) {
        setMention(at);
        setOpen(true);
      }
    },
    // Guarda o cursor ao sair do campo: o botão insere ali.
    onBlur: (e: FocusEvent<HTMLTextAreaElement>) => {
      caret.current = e.currentTarget.selectionStart;
    },
    picker: (
      <FileReferencePicker
        projectId={projectId}
        iconOnly
        className={TOOL_BUTTON}
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next) setMention(null);
        }}
        onPick={(path) => {
          const result = insertReference(text, path, mention != null ? { mention } : { caret: caret.current });
          setText(result.text);
          setMention(null);
          setOpen(false);
          requestAnimationFrame(() => {
            field.current?.focus();
            field.current?.setSelectionRange(result.caret, result.caret);
          });
        }}
      />
    ),
  };
}
