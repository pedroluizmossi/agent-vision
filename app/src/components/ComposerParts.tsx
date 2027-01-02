import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type DragEvent, type FocusEvent, type KeyboardEvent, type ReactNode, type Ref, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { ArrowRightLeftIcon, ArrowUpIcon, AtSignIcon, ChevronDownIcon, ChevronRightIcon, FileTextIcon, PaperclipIcon, PlusIcon, SlashIcon, XIcon } from "lucide-react";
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
import { AGENT_LABEL, type AgentKind, type Attachment, type Bot, type Autonomy, type ModelInfo, type Task } from "@/api";
import { attachableFiles, isImage, MAX_ATTACHMENT_BYTES, useObjectUrl } from "@/lib/attachments";
import { modelBrand, providerBrand } from "@/lib/brands";
import { modelMaker, providerMaker } from "@/lib/model-makers";
import { cx } from "@/lib/cx";
import { useBots, useModels, usePrefetchModels, useRunBot } from "@/lib/daemon";
import { useDraftState } from "@/lib/drafts";
import { defaultEffort, useEffortText, type EffortInUse } from "@/lib/effort";
import { insertReference, typedMention } from "@/lib/file-match";
import { dropImageMark, insertImageMarks, stripImageMarks } from "@/lib/image-marks";
import { botMention, insertBotMention } from "@/lib/bot-mention";
import type { MessagePart } from "@/bindings/core";
import type { PastPrompt } from "@/lib/message";
import { groupByProvider, modelDetail } from "@/lib/model-groups";
import { visibleModels } from "@/lib/model-visibility";
import { resolveModel } from "@/lib/model-variants";
import { changedOptions, effortChoices, type TurnOptions } from "@/lib/task-chat";
import { MakerIcon } from "./MakerIcon";
import type { ContextDraft } from "./ContextChips";
import { ContextPicker } from "./ContextPicker";
import { AgentFace } from "./TaskFace";
import { ImageGallery, useViewerImage } from "./ImageViewer";
import { PlainButton } from "@/components/PlainButton";

/**
 * Peças do campo de mensagem, usadas na conversa (`Composer`) e nas primeiras mensagens (novo chat e
 * bot de ajuda): arquivos anexados, `@` dos arquivos do projeto, histórico com ↑/↓ e as opções de
 * modelo e esforço. A autonomia fica na linha embaixo do campo (`ComposerLine`).
 */

/** Anexo no campo: enviando (só o arquivo local) ou já guardado no daemon. */
export interface PendingAttachment {
  key: string;
  file: File;
  saved: Attachment | null;
}

const NO_FILES: PendingAttachment[] = [];

/**
 * Arquivos do campo, de qualquer tipo. `upload` guarda cada arquivo no daemon assim que ele entra (na tarefa, ou como
 * pendente antes de a tarefa existir); o envio só libera quando todos estiverem guardados. Com `scope`
 * (`lib/drafts.ts`), os arquivos continuam no campo depois de trocar de aba e voltar. Com `field`, cada imagem deixa
 * no texto, onde está o cursor, o marcador com o número dela (`lib/image-marks.ts`).
 */
export function useAttachmentDraft(
  upload: (file: File) => Promise<Attachment>,
  disabled = false,
  scope?: string,
  field?: { text: string; setText: (text: string) => void },
) {
  const { t } = useTranslation();
  const [pending, setPending] = useDraftState(scope, "files", NO_FILES);
  const [error, setError] = useDraftState<string | null>(scope, "filesError", null);
  // O envio de um arquivo pode falhar bem depois: vale o que está no campo naquela hora.
  const latest = useRef({ pending, field });
  latest.current = { pending, field };
  // Fora da tela, o texto pode já ser outro: o arquivo que falhou sai, mas o texto não é regravado.
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => void (mounted.current = false);
  }, []);

  // Duas mudanças antes do próximo desenho (dois envios que falham juntos): a segunda parte do que a primeira deixou.
  const setMarks = (text: string) => {
    const { field } = latest.current;
    if (!field) return;
    latest.current.field = { ...field, text };
    field.setText(text);
  };
  const changePending = (change: (list: PendingAttachment[]) => PendingAttachment[]) => {
    latest.current.pending = change(latest.current.pending);
    setPending(change);
  };

  const remove = (key: string) => {
    const { pending, field } = latest.current;
    const at = imagesOf(pending).findIndex((p) => p.key === key);
    if (field && mounted.current && at >= 0) setMarks(dropImageMark(field.text, at + 1));
    changePending((list) => list.filter((p) => p.key !== key));
  };

  /** `input` é o campo de texto: diz onde o marcador entra. Sem ele, no fim. */
  const addFiles = (files: File[], input?: HTMLTextAreaElement | null) => {
    if (disabled || !files.length) return;
    setError(null);
    const { pending, field } = latest.current;
    const first = imagesOf(pending).length + 1;
    const marks = files
      .filter((file) => file.size <= MAX_ATTACHMENT_BYTES && isImage(file.type))
      .map((_, i) => `[${t("task.composer.imageNumber", { number: first + i })}]`);
    if (field && marks.length) {
      const end = field.text.length;
      const next = insertImageMarks(field.text, marks, input?.selectionStart ?? end, input?.selectionEnd ?? end);
      setMarks(next.text);
      requestAnimationFrame(() => {
        input?.focus();
        input?.setSelectionRange(next.caret, next.caret);
      });
    }
    for (const file of files) {
      if (file.size > MAX_ATTACHMENT_BYTES) {
        setError(t("task.composer.fileTooLarge", { name: file.name }));
        continue;
      }
      const key = `${file.name}:${file.size}:${Math.random()}`;
      changePending((list) => [...list, { key, file, saved: null }]);
      upload(file).then(
        (saved) => setPending((list) => list.map((p) => (p.key === key ? { ...p, saved } : p))),
        (e: Error) => {
          remove(key);
          setError(`${t("task.composer.uploadError")}: ${e.message}`);
        },
      );
    }
  };

  return {
    pending,
    disabled,
    error,
    /** O aviso de um arquivo recusado sai; os arquivos ficam. */
    dismissError: () => setError(null),
    uploading: pending.some((p) => !p.saved),
    ready: pending.flatMap((p) => (p.saved ? [p.saved] : [])),
    addFiles,
    remove,
    /** Esvazia o campo e devolve o que havia, para voltar se o envio falhar. */
    take: () => {
      const kept = pending;
      setPending([]);
      // O aviso de um arquivo recusado era desta mensagem: ela saiu sem ele.
      setError(null);
      return kept;
    },
    /** Os que voltam entram antes dos anexados enquanto o envio corria. */
    restore: (list: PendingAttachment[]) => setPending((current) => [...list, ...current]),
    onPaste: (e: ClipboardEvent<HTMLTextAreaElement>) => {
      const files = attachableFiles(e.clipboardData?.files);
      if (!files.length) return;
      e.preventDefault();
      addFiles(files, e.currentTarget);
    },
    onDragOver: (e: DragEvent<HTMLElement>) => {
      if (!disabled && e.dataTransfer?.types.includes("Files")) e.preventDefault();
    },
    onDrop: (e: DragEvent<HTMLElement>) => {
      const files = attachableFiles(e.dataTransfer?.files);
      if (!files.length) return;
      e.preventDefault();
      addFiles(files, e.currentTarget.querySelector<HTMLTextAreaElement>(MESSAGE_INPUT));
    },
  };
}

/** O campo de texto da caixa de mensagem (`MessageBox`). */
const MESSAGE_INPUT = ".av-message-box textarea";

/** As imagens do campo, na ordem que as numera. Vale o tipo do arquivo, que não muda depois de guardado. */
export const imagesOf = (list: PendingAttachment[]) => list.filter((p) => isImage(p.file.type));

export type AttachmentDraft = ReturnType<typeof useAttachmentDraft>;

/** Os arquivos do campo, com o botão de tirar cada um. */
export function AttachmentStrip({ draft }: { draft: AttachmentDraft }) {
  const { t } = useTranslation();
  if (!draft.pending.length) return null;
  const images = imagesOf(draft.pending);
  return (
    <ImageGallery>
      <ul aria-label={t("task.composer.attachments")} className="flex flex-wrap gap-2">
        {draft.pending.map((p) => <PendingThumb key={p.key} item={p} number={images.indexOf(p) + 1} onRemove={() => draft.remove(p.key)} />)}
      </ul>
    </ImageGallery>
  );
}

/** O número da imagem na mensagem, sobre a miniatura: o mesmo do marcador `[Imagem 1]` no texto. */
export function ImageNumber({ number }: { number: number }) {
  const { t } = useTranslation();
  return (
    <span className="bg-bg/80 text-fg pointer-events-none absolute bottom-0.5 left-0.5 rounded-sm px-1 text-xs font-medium tabular-nums">
      <span className="sr-only">{t("task.composer.imageNumber", { number })}</span>
      <span aria-hidden>{number}</span>
    </span>
  );
}

function PendingThumb({ item, number, onRemove }: { item: PendingAttachment; /** 0: não é imagem. */ number: number; onRemove: () => void }) {
  const { t } = useTranslation();
  // A imagem que o navegador não desenha (AVIF num WebKitGTK antigo) fica como cartão com o nome.
  const [broken, setBroken] = useState(false);
  // Guardado, vale o tipo que o daemon viu no conteúdo: um `.png` que não é PNG não tem miniatura.
  const preview = isImage(item.saved?.mime ?? item.file.type);
  const image = preview && !broken;
  const url = useObjectUrl(preview ? item.file : null);
  const name = item.file.name || t("task.composer.attachmentAlt");
  const { open, viewerKey } = useViewerImage({ name, blob: item.file });
  return (
    <li
      data-viewer-key={image ? viewerKey : undefined}
      className={cx(
        "border-line relative overflow-hidden rounded-md border",
        image ? "size-16" : "flex h-16 max-w-56 items-center gap-2 px-3 pe-7",
        !item.saved && "opacity-60",
      )}
      title={name}
    >
      {image ? (
        url && (
          <PlainButton onClick={open} aria-label={t("transcript.viewAttachment", { name })} className="block size-full cursor-zoom-in">
            <img src={url} alt={name} onError={() => setBroken(true)} className="size-full object-cover" />
          </PlainButton>
        )
      ) : (
        <>
          <FileTextIcon aria-hidden className="text-muted-fg size-5 shrink-0" />
          <span className="min-w-0 truncate text-xs">{name}</span>
        </>
      )}
      {number > 0 && <ImageNumber number={number} />}
      {!item.saved && <span className="sr-only">{t("task.composer.uploading")}</span>}
      <PlainButton
        onClick={onRemove}
        aria-label={t("task.composer.removeAttachment", { name })}
        className="bg-bg/80 text-fg absolute top-0.5 right-0.5 rounded-pill p-0.5"
      >
        <XIcon aria-hidden className="size-3" />
      </PlainButton>
    </li>
  );
}

/** O seletor de arquivos escondido, aberto por quem tem o `input`. */
function AttachInput({ draft, input }: { draft: AttachmentDraft; input: Ref<HTMLInputElement> }) {
  return (
    <input
      ref={input}
      type="file"
      multiple
      hidden
      onChange={(e) => {
        draft.addFiles(attachableFiles(e.currentTarget.files), e.currentTarget.closest("form")?.querySelector<HTMLTextAreaElement>(MESSAGE_INPUT));
        e.currentTarget.value = "";
      }}
    />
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
      <AttachInput draft={draft} input={input} />
      <Button
        aria-label={t("task.composer.attach")}
        title={t("task.composer.attach")}
        className={children ? className : cx(TOOL_BUTTON, className)}
        onClick={() => input.current?.click()} disabled={draft.disabled}
      >
        <PaperclipIcon aria-hidden className={children ? "size-3.5" : "size-4"} />
        {children && <span>{children}</span>}
      </Button>
    </>
  );
}

/** O `+` do campo da conversa: anexar, `@` e comandos de barra num menu só. */
export function AddMenu({ draft, trigger, disabled, onReference, onCommands }: {
  draft: AttachmentDraft;
  /** Os menus do `@` e da `/` abrem neste botão. */
  trigger: Ref<HTMLButtonElement>;
  disabled: boolean;
  onReference?: () => void;
  /** Sem ele, a CLI ainda não informou comandos. */
  onCommands?: () => void;
}) {
  const { t } = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  // O menu devolve o foco ao botão ao fechar: o outro abre depois, para não perder o foco para ele.
  const after = (open: () => void) => () => setTimeout(open);
  return (
    <>
      <AttachInput draft={draft} input={input} />
      <Menu>
        <MenuTrigger ref={trigger} render={<Button />} disabled={disabled} aria-label={t("composer.add")} title={t("composer.add")} className={TOOL_BUTTON}>
          <PlusIcon aria-hidden className="size-4.5" />
        </MenuTrigger>
        <MenuContent>
          <MenuItem disabled={draft.disabled} onSelect={() => input.current?.click()}>
            <PaperclipIcon aria-hidden className="size-4" /> {t("task.composer.attach")}
          </MenuItem>
          <MenuItem disabled={!onReference} onSelect={onReference && after(onReference)}>
            <AtSignIcon aria-hidden className="size-4" /> {t("delegate.insertReference")}
          </MenuItem>
          {onCommands && (
            <MenuItem onSelect={after(onCommands)}>
              <SlashIcon aria-hidden className="size-4" /> {t("composer.commands")}
            </MenuItem>
          )}
        </MenuContent>
      </Menu>
    </>
  );
}

/**
 * ↑ com o campo vazio (ou mostrando o histórico) traz o pedido anterior; ↓ volta. `history` vai do
 * mais novo para o mais velho. Devolve o `onKeyDown` do campo, o `onChange` que sai do histórico ao
 * editar e o `reset` para depois do envio. As imagens do pedido não voltam, nem os marcadores delas.
 */
export function useHistoryKeys(entries: PastPrompt[], text: string, setText: (text: string) => void, recall?: (parts: MessagePart[]) => void) {
  const history = useMemo(() => entries.map((entry) => ({ ...entry, text: stripImageMarks(entry.text) })).filter((entry) => entry.text), [entries]);
  /** Põe no campo o pedido da posição `to`, com o que foi com ele; em -1, o campo volta a ficar vazio. */
  const go = (to: number) => {
    setAt(to);
    setText(history[to]?.text ?? "");
    recall?.(history[to]?.parts ?? []);
  };
  // Posição no histórico (-1: o texto digitado).
  const [at, setAt] = useState(-1);
  return {
    onKeyDown: (e: KeyboardEvent<HTMLTextAreaElement>) => {
      if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
      // Com modificador é seleção ou atalho, não o histórico.
      if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const browsing = at >= 0 && text === history[at]?.text;
      if (!browsing && text !== "") return;
      // Fora do histórico (outro chat no mesmo campo, texto limpo por fora), a posição guardada não vale mais.
      const next = browsing ? at + 1 : 0;
      if (e.key === "ArrowUp" && e.currentTarget.selectionStart === 0 && next < history.length) {
        e.preventDefault();
        go(next);
        // Como o ↑ só sai do começo, o ↓ só sai do fim: no meio de um pedido de várias linhas, ele desce uma.
      } else if (e.key === "ArrowDown" && browsing && e.currentTarget.selectionStart === text.length) {
        e.preventDefault();
        go(at - 1);
      }
    },
    onChange: (value: string) => {
      setText(value);
      if (at >= 0 && value !== history[at]?.text) setAt(-1);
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
 * O texto passou de uma linha ao lado dos botões: ele ganha a largura toda e os botões descem. Com mais largura o
 * mesmo texto pode caber numa linha, então a volta não olha a altura (a caixa ficaria trocando a cada tecla): vale
 * quando o texto fica menor do que era ao quebrar.
 */
function useWrapped(row: RefObject<HTMLDivElement | null>, text: string): boolean {
  const [since, setSince] = useState<number | null>(null);
  const back = since != null && text.length < since && !text.includes("\n");
  if (back) setSince(null);
  const wrapped = since != null && !back;
  useLayoutEffect(() => {
    const field = row.current?.querySelector("textarea");
    if (wrapped || !text || !field) return;
    const style = getComputedStyle(field);
    const height = field.scrollHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    if (text.includes("\n") || height > parseFloat(style.lineHeight) * 1.5) setSince(text.length);
  }, [row, text, wrapped]);
  return wrapped;
}

/**
 * Caixa de mensagem dos apps de chat: uma borda só, com os arquivos anexados no alto e, numa linha, as
 * ferramentas (`start`: anexar, `@`), o texto e as ações (`end`: modelo, enviar). O texto longo cresce para
 * cima e os botões ficam embaixo.
 */
export function MessageBox({ draft, label, error, top, start, end, text, children }: {
  draft: AttachmentDraft;
  label: string;
  error: string | null;
  /** No alto da caixa, embaixo dos arquivos: as referências. */
  top?: ReactNode;
  start?: ReactNode;
  end?: ReactNode;
  /** O texto do campo. Com ele, tudo fica numa linha em qualquer largura até o texto quebrar ({@link useWrapped}). */
  text?: string;
  children: ReactNode;
}) {
  const row = useRef<HTMLDivElement>(null);
  const wrapped = useWrapped(row, text ?? "");
  return (
    <Field invalid={error != null} className="flex flex-col gap-1">
      <FieldLabel className="sr-only">{label}</FieldLabel>
      <div className="av-message-box border-line flex flex-col rounded-lg border bg-[var(--av-surface,var(--ui-background))]">
        {draft.pending.length > 0 && (
          <div className="px-3 pt-2.5">
            <AttachmentStrip draft={draft} />
          </div>
        )}
        {top}
        {text != null ? (
          // A ordem muda só no CSS: o campo é o mesmo, sem perder o foco nem o cursor.
          <div ref={row} data-wrapped={wrapped || undefined} className={cx("flex items-end px-1.5 py-1", wrapped && "flex-wrap")}>
            <div className={cx("flex min-w-0 flex-col", wrapped ? "basis-full" : "order-2 flex-1")}>{children}</div>
            <div className={cx("flex shrink-0 items-center py-1", !wrapped && "order-1")}>{start}</div>
            <div className={cx("ms-auto flex shrink-0 items-center py-1", !wrapped && "order-3")}>{end}</div>
          </div>
        ) : (
          // O texto vem primeiro no DOM, para o Tab continuar indo do campo às ferramentas.
          <div className="@container">
            <div className="flex flex-wrap items-end px-1.5 pb-1.5 @lg:flex-nowrap @lg:py-1">
              <div className="flex min-w-0 basis-full flex-col @lg:order-2 @lg:flex-1 @lg:basis-0">{children}</div>
              <div className="flex shrink-0 items-center gap-0.5 @lg:order-1 @lg:py-1">{start}</div>
              <div className="ms-auto flex min-w-0 items-center gap-1 @lg:order-3 @lg:shrink-0 @lg:py-1">{end}</div>
            </div>
          </div>
        )}
      </div>
      {error && <FieldError match>{error}</FieldError>}
    </Field>
  );
}

/** Enviar: botão na cor de destaque, com o canto do tema, que só acende quando há o que mandar. */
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
      className="bg-primary text-primary-fg border-primary size-8 shrink-0 rounded-md p-0 disabled:opacity-40"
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
  /** O esforço padrão com que a conversa rodou, se a CLI o gravou: sem escolha nova, é o que segue valendo. */
  effortUsed?: string | null;
}

/**
 * Modelo e esforço do próximo envio, como nos apps de chat (Claude, ChatGPT, Gemini): um
 * botão ao lado do enviar mostra o que vale ("Sonnet 5.5 · Alto") e abre um menu com os modelos e o
 * submenu de esforço. Os níveis de esforço seguem o modelo escolhido e o padrão de cada
 * um vem marcado. Sem escolha, o botão mostra o esforço padrão mais apagado, ou diz que a CLI não o informa. Escolha diferente da tarefa deixa o botão destacado. `agent` nulo (ainda não se sabe
 * qual) desliga o botão; `onOpen` avisa quando o usuário abre, para quem só carrega o agent sob demanda.
 * `others` traz os outros agents, cada um num submenu: escolher um modelo ali troca também o agent
 * (`onAgentChange`). Os catálogos são adiantados: o do agent no mouse ou foco, os outros com o menu aberto.
 */
export function TurnOptionsButton({ agent, account, base, options, setOptions, onOpen, others = [], onAgentChange, effortOnly = false, line = false, field, handoff }: {
  agent: AgentKind | null;
  /** Conta do Claude Code de quem é o catálogo; sem ela, a principal. */
  account?: string | null;
  base: TurnBase;
  options: TurnOptions;
  setOptions: (options: TurnOptions) => void;
  onOpen?: () => void;
  others?: AgentKind[];
  onAgentChange?: (agent: AgentKind, options: TurnOptions) => void;
  /** Com o agent trabalhando, só o esforço muda na próxima mensagem. */
  effortOnly?: boolean;
  /** Na linha embaixo do campo: mais baixo e com o ícone do agent (ou o nome, com os rostos desligados). */
  line?: boolean;
  /** Num formulário, e não no campo de mensagem: o nome do campo. O botão ganha a forma de campo e mostra a CLI. */
  field?: string;
  /** A conversa que já começou segue com outra CLI numa conversa nova; `blocked`: por que não agora. */
  handoff?: { run: () => void; blocked: string | null };
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const prefetch = usePrefetchModels();
  const warm = () => {
    if (agent) prefetch(agent, account);
  };
  const changed = Object.keys(changedOptions(base, { model: options.model, effort: options.effort })).length > 0;
  const used = !changed && !base.effort ? base.effortUsed : null;
  // O catálogo abre a CLI: só no menu, ou quando é ele que diz o esforço padrão. É um por agent e conta, guardado aqui e no daemon.
  const models = useModels(agent ?? "claude_code", agent != null && (open || (!(options.effort ?? base.effort) && !used)), account);
  const known = agent ? (models.data ?? []) : [];
  // Uma tarefa antiga guarda a variante de um esforço (`gemini-4-neon-high`): aqui ela é a família com aquele esforço.
  const chosen = options.model ?? base.model ?? "";
  const variant = chosen ? resolveModel(known, chosen) : null;
  const model = variant?.model.id ?? chosen;
  const effort = options.effort ?? (base.effort || variant?.effort) ?? "";
  const defaultModel = known.find((m) => m.default);
  const target = model ? known.find((m) => m.id === model) : defaultModel;
  const effortText = useEffortText();
  const unchosen = agent && (models.data || models.isError) ? defaultEffort(known, model || null) : null;
  const inUse: EffortInUse = effort ? { effort, chosen: true } : used ? { effort: used, chosen: false } : unchosen;
  const efforts = effortChoices(known, model, effort);
  const loading = (agent == null || models.isFetching) && !known.length;
  const modelName = agent && open && loading && !model ? t("delegate.loadingModels") : model ? (target ? target.name : model) : (defaultModel?.name ?? t("task.composer.defaultModelShort"));
  const groups = groupByProvider(known);
  // Com vários providers o mesmo modelo aparece em mais de um: o botão diz de qual é o escolhido.
  const named = model && target?.provider && groups.length > 1 ? `${modelName} (${target.provider})` : modelName;
  // No novo chat, escolher um modelo também escolhe a CLI.
  const combined = line && agent != null && onAgentChange != null;
  // O botão mostra a CLI pelo ícone; o nome acessível a diz por extenso.
  const summary = [combined && AGENT_LABEL[agent], named, effortText.full(inUse)].filter(Boolean).join(" · ");
  // O esforço escolhido troca a variante pela família: com ela, voltar ao padrão não mudaria nada.
  const chooseEffort = (next: string) => setOptions({ ...options, ...(variant?.effort && !effortOnly ? { model } : {}), effort: next });
  const chooseModel = (next: string) => {
    // O esforço só fica se o novo modelo também o aceitar.
    const keep = effort === "" || effortChoices(known, next, "").includes(effort);
    setOptions({ ...options, model: next, ...(!keep ? { effort: "" } : variant?.effort ? { effort } : {}) });
  };
  const modelItems = [
    { value: "", label: defaultModel ? t("delegate.defaultModelNamed", { name: defaultModel.name }) : t("delegate.defaultModel") },
    ...(model && !known.some((m) => m.id === model) ? [{ value: model, label: model }] : []),
  ];
  const effortItems = [
    { value: "", label: effortText.unchosen(unchosen) },
    ...efforts.map((id) => ({ value: id, label: effortText.name(id) })),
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
        onPointerEnter={warm}
        onFocus={warm}
        // Sem agent e sem `onOpen` não há o que mostrar; com `onOpen`, abrir é o que carrega o agent.
        disabled={agent == null && !onOpen}
        aria-label={field ? `${field}: ${agent ? `${AGENT_LABEL[agent]} · ` : ""}${summary}` : t(changed ? "task.composer.optionsChangedNamed" : "task.composer.optionsNamed", { summary })}
        title={field ? undefined : t(changed ? "task.composer.optionsChangedNamed" : "task.composer.optionsNamed", { summary })}
        className={field ? "w-72 max-w-full gap-2 font-normal" : cx(
          "gap-1 border-transparent bg-transparent text-xs shadow-none",
          combined ? "h-6 max-w-96 min-w-0 px-0" : line ? "h-6 max-w-80 min-w-0 px-1" : "h-8 max-w-72 px-2",
          changed ? "text-primary" : "text-muted-fg hover:text-fg",
        )}
      >
        {field && agent && <><AgentFace agent={agent} size="xs" /><span className="shrink-0">{AGENT_LABEL[agent]}</span></>}
        {line && agent && <AgentFace agent={agent} size="xs" fallback={<span className="shrink-0">{AGENT_LABEL[agent]}</span>} />}
        <span className={cx("flex min-w-0", field && "text-muted-fg flex-1 text-start")}>
          <span className="min-w-0 truncate">{named}</span>
          {inUse && <span className={cx("shrink-0 whitespace-pre", (inUse === "unknown" || !inUse.chosen) && "opacity-70")}>{` · ${effortText.short(inUse)}`}</span>}
        </span>
        <ChevronDownIcon aria-hidden className="size-3.5 shrink-0" />
      </MenuTrigger>
      <MenuContent className="min-w-64">
        {!effortOnly && <MenuRadioGroup value={model} onValueChange={(value) => typeof value === "string" && chooseModel(value)}>
          <MenuGroupLabel className="text-muted-fg text-xs">{agent && others.length ? AGENT_LABEL[agent] : t("delegate.model")}</MenuGroupLabel>
          {!loading && modelItems.map((item) => (
            <MenuRadioItem key={item.value || "default"} value={item.value}>
              <MenuItemIndicator />
              {item.label}
            </MenuRadioItem>
          ))}
          {loading && (
            <MenuItem disabled value="loading">{t("delegate.loadingModels")}</MenuItem>
          )}
          <ModelGroups
            models={visibleModels(known, model)}
            chosen={model}
            list={(items) => items.map((m) => (
              <MenuRadioItem key={m.id} value={m.id}>
                <MenuItemIndicator />
                <ModelName agent={agent} model={m} siblings={items} />
              </MenuRadioItem>
            ))}
            group={(items) => (
              <MenuRadioGroup value={model} onValueChange={(value) => typeof value === "string" && chooseModel(value)}>{items}</MenuRadioGroup>
            )}
          />
        </MenuRadioGroup>}
        {others.length > 0 && <MenuSeparator />}
        {others.map((kind) => (
          <AgentModels
            key={kind}
            agent={kind}
            load={open}
            onChoose={(next, catalog) => {
              const keep = effort === "" || effortChoices(catalog, next, "").includes(effort);
              onAgentChange?.(kind, { ...options, model: next, effort: keep ? effort : "" });
            }}
          />
        ))}
        {effortOnly && (
          <MenuRadioGroup value={effort} onValueChange={(value) => typeof value === "string" && chooseEffort(value)}>
            <MenuGroupLabel className="text-muted-fg text-xs">{t("delegate.effort")}</MenuGroupLabel>
            {effortItems.map((item) => (
              <MenuRadioItem key={item.value || "default"} value={item.value}>
                <MenuItemIndicator />
                {item.label}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        )}
        {!effortOnly && <MenuSeparator />}
        {!effortOnly && <MenuSub>
          <MenuSubTrigger>
            <span className="flex-1">{t("delegate.effort")}</span>
            <span className="text-muted-fg text-xs">{effortText.full(inUse) || t("task.composer.defaultModelShort")}</span>
            <ChevronRightIcon aria-hidden className="size-3.5" />
          </MenuSubTrigger>
          <MenuSubContent className="min-w-52">
            <MenuRadioGroup value={effort} onValueChange={(value) => typeof value === "string" && chooseEffort(value)}>
              {effortItems.map((item) => (
                <MenuRadioItem key={item.value || "default"} value={item.value}>
                  <MenuItemIndicator />
                  {item.label}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuSubContent>
        </MenuSub>}
        {handoff && <MenuSeparator />}
        {handoff && <MenuItem value="handoff" disabled={handoff.blocked != null} onSelect={handoff.run}>
          <ArrowRightLeftIcon aria-hidden className="size-4 shrink-0" />
          <span className="flex min-w-0 flex-col">
            {t("session.handoff")}
            {handoff.blocked && <span className="text-muted-fg max-w-64 text-xs whitespace-normal">{handoff.blocked}</span>}
          </span>
        </MenuItem>}
        {!field && <MenuSeparator />}
        {!field && <p className="text-muted-fg px-2 py-1 text-xs">{t("task.composer.optionsHint")}</p>}
      </MenuContent>
    </Menu>
  );
}

/** Os modelos do catálogo: direto na lista ou, com mais de um provider, um submenu para cada. */
function ModelGroups({ models, chosen, list, group = (items) => items }: {
  models: ModelInfo[];
  chosen?: string;
  list: (models: ModelInfo[]) => ReactNode;
  group?: (items: ReactNode) => ReactNode;
}) {
  const groups = groupByProvider(models);
  if (groups.length < 2) return list(models);
  return groups.map(({ provider, models: items }) => {
    if (!provider) return <Fragment key="">{list(items)}</Fragment>;
    const current = items.find((m) => m.id === chosen);
    return (
      <MenuSub key={provider}>
        <MenuSubTrigger>
          <span className="flex min-w-0 flex-1 items-center gap-1.5">
            <MakerIcon maker={providerMaker(provider)} brand={providerBrand(provider)} />
            {provider}
          </span>
          {current && <span className="text-muted-fg max-w-40 truncate text-xs">{current.name}</span>}
          <ChevronRightIcon aria-hidden className="size-3.5" />
        </MenuSubTrigger>
        <MenuSubContent className="min-w-52">{group(list(items))}</MenuSubContent>
      </MenuSub>
    );
  });
}

/** O nome do modelo, com o ícone da empresa quando a lista mistura mais de uma. */
function ModelName({ agent, model, siblings }: { agent: AgentKind | null; model: ModelInfo; siblings: ModelInfo[] }) {
  const detail = modelDetail(siblings, model);
  const maker = agent && modelMaker(agent, model.id);
  const mixed = agent != null && siblings.some((m) => modelMaker(agent, m.id) !== maker);
  return (
    <span className="flex min-w-0 items-center gap-2">
      {mixed && <MakerIcon maker={maker} brand={modelBrand(agent, model.id, model.provider)} />}
      <span className="flex min-w-0 flex-col">
        {model.name}
        {detail && <span className="text-muted-fg text-xs">{detail}</span>}
      </span>
    </span>
  );
}

/** Os modelos de outro agent, num submenu; o catálogo é buscado já com o menu de fora aberto (`load`). */
function AgentModels({ agent, load, onChoose }: { agent: AgentKind; load: boolean; onChoose: (model: string, catalog: ModelInfo[]) => void }) {
  const { t } = useTranslation();
  const models = useModels(agent, load);
  const known = models.data ?? [];
  // Sem o catálogo, "Padrão do agent" pareceria a única opção: ele só entra com a resposta (ou a falha).
  const loading = models.isFetching && !known.length;
  const standard = known.find((m) => m.default);
  return (
    <MenuSub>
      <MenuSubTrigger>
        <AgentFace agent={agent} size="xs" />
        <span className="flex-1">{AGENT_LABEL[agent]}</span>
        <ChevronRightIcon aria-hidden className="size-3.5" />
      </MenuSubTrigger>
      <MenuSubContent className="min-w-52">
        {!loading && (
          <MenuItem value={`${agent}:`} onSelect={() => onChoose("", known)}>
            {standard ? t("delegate.defaultModelNamed", { name: standard.name }) : t("delegate.defaultModel")}
          </MenuItem>
        )}
        <ModelGroups
          models={visibleModels(known)}
          list={(items) => items.map((m) => (
            <MenuItem key={m.id} value={`${agent}:${m.id}`} onSelect={() => onChoose(m.id, known)}>
              <ModelName agent={agent} model={m} siblings={items} />
            </MenuItem>
          ))}
        />
        {loading && (
          <MenuItem disabled value={`${agent}:loading`}>{t("delegate.loadingModels")}</MenuItem>
        )}
      </MenuSubContent>
    </MenuSub>
  );
}

/**
 * Arquivos e pastas do projeto, como no Delegar: o seletor abre pelo botão ou ao digitar `@` e põe `@caminho`
 * no texto. Sem projeto nem bots, o botão fica desligado. `field` é o `ref` do campo
 * (junto com o de quem usa o campo, se houver); `detect` vai no `onValueChange`, antes de trocar o texto.
 */
export function useFileMention(
  projectId: string | undefined,
  text: string,
  setText: (text: string) => void,
  outer?: Ref<HTMLTextAreaElement>,
  /** Os bots que o `@` também lista (a conversa, issue #57): escolher um põe `@<bot>` no começo da mensagem. */
  bots?: Bot[],
  context?: ContextDraft,
  /** O botão que abre o menu, quando não é o `@` próprio (o `+` da conversa). */
  anchor?: HTMLElement | null,
) {
  const field = useRef<HTMLTextAreaElement | null>(null);
  const [open, setOpen] = useState(false);
  // Posição do `@` digitado; `null` quando o seletor abriu pelo botão (insere no cursor).
  const [mention, setMention] = useState<number | null>(null);
  const caret = useRef(0);
  const apply = (result: { text: string; caret: number }) => {
    setText(result.text);
    setMention(null);
    setOpen(false);
    requestAnimationFrame(() => {
      field.current?.focus();
      field.current?.setSelectionRange(result.caret, result.caret);
    });
  };
  return {
    ref: (el: HTMLTextAreaElement | null) => {
      field.current = el;
      if (typeof outer === "function") outer(el);
      else if (outer) (outer as { current: HTMLTextAreaElement | null }).current = el;
    },
    detect: (value: string) => {
      const at = projectId || bots?.length ? typedMention(text, value) : null;
      if (at != null) {
        setMention(at);
        setOpen(true);
      }
    },
    // Guarda o cursor ao sair do campo: o botão insere ali.
    onBlur: (e: FocusEvent<HTMLTextAreaElement>) => {
      caret.current = e.currentTarget.selectionStart;
    },
    show: projectId || bots ? () => setOpen(true) : undefined,
    picker: (
      <ContextPicker
        anchor={anchor}
        finalFocus={anchor === undefined ? undefined : () => field.current}
        projectId={projectId}
        iconOnly
        className={TOOL_BUTTON}
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next) setMention(null);
        }}
        onPick={(path) => apply(insertReference(text, path, mention != null ? { mention } : { caret: caret.current }))}
        conversation={context && !context.full && !context.busy ? {
          taskId: context.taskId,
          add: (option) => {
            context.add(option);
            const at = mention ?? caret.current;
            apply({ text: mention == null ? text : text.slice(0, at) + text.slice(at + 1), caret: at });
          },
        } : undefined}
        bots={bots}
        onPickBot={bots ? (bot) => apply(insertBotMention(text, bot, bots, mention)) : undefined}
      />
    ),
  };
}

/**
 * O `@bot` na primeira mensagem (chat novo e conversa do projeto). O resultado do bot só volta a uma conversa que já
 * tem sessão, então ela abre com um aviso ao agent (o pedido é do bot, não dele) e, criada, o pedido vai ao bot como
 * subtarefa dela, sem contexto; daí em diante é o `@bot` da conversa aberta (`Composer`).
 */
export function useOpeningBot(text: string, enabled = true) {
  const { t } = useTranslation();
  const bots = useBots(enabled).data;
  const runBot = useRunBot();
  // Desligado, a lista ainda pode estar no cache (a barra de abas a lê): a menção não vale mesmo assim.
  const asked = enabled && bots ? botMention(text, bots) : null;
  return {
    bots,
    asked,
    /** A primeira mensagem da conversa: com a menção, o aviso ao agent; sem ela, o texto. */
    opening: asked
      ? t(asked.prompt ? "bots.mention.opening" : "bots.mention.openingMission", { bot: asked.bot.name, prompt: asked.prompt })
      : text.trim(),
    hint: asked ? <p className="text-muted-fg text-xs">{t("bots.mention.opens", { bot: asked.bot.name })}</p> : null,
    /** Pede ao bot citado como subtarefa de `task`. A conversa já abriu: a falha vira aviso, e ela segue. */
    ask: async (task: Task, parts: MessagePart[] = []) => {
      if (!asked) return;
      try {
        await runBot.mutateAsync({
          botId: asked.bot.id,
          input: { prompt: asked.prompt, ...(parts.length && { parts }), source: "manual", parent_id: task.id, context: false, client_ref: `ask-${task.id}` },
        });
      } catch (e) {
        toast.error(t("bots.mention.askFailed", { bot: asked.bot.name }), { description: (e as Error).message });
      }
    },
  };
}
