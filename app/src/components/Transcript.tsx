import { createContext, Fragment, memo, useContext, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import {
  AlertTriangleIcon,
  BellIcon,
  BotIcon,
  BrainIcon,
  ChevronRightIcon,
  FileCheckIcon,
  FileTextIcon,
  LockIcon,
  MessageSquareIcon,
  MoonIcon,
  SendIcon,
  CheckCircle2Icon,
  FilePenIcon,
  GlobeIcon,
  HourglassIcon,
  InboxIcon,
  InfoIcon,
  LoaderCircleIcon,
  TerminalIcon,
  WrenchIcon,
  XCircleIcon,
} from "lucide-react";
import { Avatar, AvatarFallback } from "@ui-sdk/react/avatar";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { DeliveryItem, NodeRef } from "@/api";
import { placeByTime, type TimelineItem } from "@/lib/transcript-extras";
import { agentNotes, agentToolCall, type AgentNote, type AgentToolCall } from "@/lib/agent-messages";
import { subagentsOf } from "@/lib/cli-subagents";
import { openedNames, openedSessions } from "@/lib/subagents";
import { SubagentButton, useMovedWork, useSubagentScope } from "./SubagentScope";
import { initials, participantColor } from "@/lib/comms";
import { OpenBeside } from "./SubtaskPanel";
import { cx } from "@/lib/cx";
import { useTranscriptWindow } from "@/hooks/use-transcript-window";
import { TEXT_ENTRY_MS } from "@/lib/text-motion";
import { useUserSettings } from "@/lib/settings-context";
import type { TranscriptLevel } from "@/lib/user-settings";
import { fileChanges, inputFiles, workCounts, workKind, type FileChange, type WorkKind } from "@/lib/work-summary";
import { cost, count, elapsed, shortId, timeOfDay, toolSummary } from "@/lib/format";
import { attachmentLabel, canOpenInTab, isDownloadOnly, isImage, useAttachment } from "@/lib/attachments";
import { AttachmentDownload } from "./AttachmentDownload";
import { ImageNumber } from "./ComposerParts";
import { useTaskPartial } from "@/lib/daemon";
import { resultPlace, withPartial, type TranscriptMessage, hasOpenPermission, messageText, metadataOf, turnOf, type NoticeLine, type PermissionEntry, type TechnicalLine } from "@/lib/transcript";
import type { Attachment, ToolImage } from "@/api";
import { CodeBlock, Markdown, MarkdownComponents } from "./Content";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { MessageButtons, MessageMenu } from "./PluginSurfaces";
import { CopyButton } from "./CopyButton";
import { RewindButton, RewoundRow } from "./RewindMessage";
import { PermissionBlock } from "./PermissionCard";
import { StatusBadge } from "./StatusBadge";
import { ImageViewer, ToolImageGallery, ToolImages } from "./ToolImages";
import { GifImage } from "./GifImage";
import { isServiceProposal, proposalOf } from "@/lib/service-proposal";
import { isEditPreview, ToolEdit } from "./EditPreview";
import { ChangeRoots, ChangedFilesList, ChangedFilesTotals } from "./ChangedFiles";
import { ProposalFolder, ServiceProposal } from "./ServiceProposal";
import { permissionPreview, TRANSCRIPT_LINES } from "@/lib/permissions";
import { PanelPlace, RefusedPanels } from "@/lib/agent-panel";
import { panelsAsText } from "@/lib/agent-panel-text";
import { AgentImageTask, agentMarkdownComponents } from "./AgentImage";
import { AnswerMarkdown, RunFolder } from "./RunCommand";

type ToolCall = Extract<MessagePart, { type: "tool-call" }>;
type ToolResult = Extract<MessagePart, { type: "tool-result" }>;

const TOOL_ICONS: Record<string, typeof WrenchIcon> = {
  Bash: TerminalIcon,
  shell: TerminalIcon,
  Edit: FilePenIcon,
  Write: FilePenIcon,
  MultiEdit: FilePenIcon,
  file_change: FilePenIcon,
  WebFetch: GlobeIcon,
  WebSearch: GlobeIcon,
  web_search: GlobeIcon,
};

/**
 * O resultado de uma tarefa encerrada ou, em `reply`, uma resposta de uma tarefa ainda aberta.
 */
export type TaskResult = { text: string; failed: boolean; reply?: boolean };

export const RESULT_ID = "task-result";

interface Props {
  messages: ReadonlyArray<UIMessage>;
  running: boolean;
  /** Quanto mostrar; sem valor, a preferência "Detalhe da conversa". */
  level?: TranscriptLevel;
  result?: TaskResult | null;
  /** Sessão ou tarefa de um agent pelo nome que as mensagens usam (`delta`, `team-lead`), para virar link. */
  agentLink?: AgentLink;
  /** Tarefa dona da conversa, para mostrar os anexos dos pedidos. */
  taskId?: string;
  /** Nome de uma subtarefa pelo id, para as linhas de entrega. */
  taskLabel?: (id: string) => string | undefined;
  /** Quantas subtarefas faltam entregar: aparece no fim da conversa. */
  awaiting?: number;
  /**
   * O pedido de permissão aberto vai no lugar do campo da conversa (`Composer`); aqui fica só a linha que diz isso.
   * Sem campo (ou sem esta opção), o cartão aparece na conversa.
   */
  permissionDock?: boolean;
  /**
   * Anima o texto que chega com a conversa aberta (`lib/text-motion.ts`). O que já estava na tela ao abrir
   * aparece parado. Padrão: ligado.
   */
  animateNew?: boolean;
  /** As pastas conhecidas (worktree, repositório, pasta da tarefa ou da sessão): os arquivos mudados aparecem relativos a elas. */
  roots?: ReadonlyArray<string | null | undefined>;
  /** Onde o agent roda: os blocos de comando das respostas ganham **Executar no terminal**, nesta pasta. */
  runDir?: string;
  /** Rosto e nome de quem responde (`TaskFaceLine`), acima de cada resposta. Fica no `li`: a mensagem não muda por ele. */
  face?: ReactNode;
  /** Rosto de uma subtarefa pelo id, para as linhas de entrega. */
  taskFace?: (id: string) => ReactNode;
  /**
   * O que não é evento da conversa mas tem hora (os pedidos a bots), encaixado entre as mensagens pelo horário
   * (`lib/transcript-extras.ts`). Cada item é um `li` próprio: as mensagens não mudam de identidade por causa dele.
   */
  extras?: ReadonlyArray<TimelineItem<ReactNode>>;
  /**
   * Monta só o fim da conversa e traz o resto ao rolar para cima (`hooks/use-transcript-window.ts`). Para telas que
   * abrem no fim; a sessão local abre no começo e monta tudo.
   */
  windowed?: boolean;
  /** Com `windowed`, a mensagem em que a leitura parou: a conversa já abre com ela montada. */
  openAt?: string;
  /** A primeira mensagem que chegou com a pessoa fora da conversa: leva a linha "Novo desde que você saiu". */
  newFrom?: string;
}

/** A mensagem de cada item da conversa. Só o texto do agent a repassa como `PanelPlace`. */
const MessageId = createContext<string | null>(null);

type AgentLink = (name: string) => NodeRef | null;

/** Cor do agent pelo nome, a mesma da aba Comunicação. */
const agentColor = (name: string) => ({ "--chat": participantColor(name) }) as CSSProperties;

/** Isola a atualização do texto ao vivo do restante da tela. */
export function LiveTranscript({ messages, streaming, ...props }: Omit<Props, "messages"> & {
  messages: TranscriptMessage[];
  taskId: string;
  streaming: boolean;
}) {
  const partial = useTaskPartial(props.taskId);
  const visible = useMemo(() => withPartial(messages, streaming ? partial : null), [messages, streaming, partial]);
  return <Transcript {...props} messages={visible} />;
}

export function Transcript({ messages, running, level: chosen, result, agentLink, taskId, taskLabel, awaiting = 0, animateNew = true, permissionDock = false, roots: rootList, runDir, face, taskFace, extras, windowed = false, openAt, newFrom }: Props) {
  const { t } = useTranslation();
  const { start, list, sentinel, revealAll } = useTranscriptWindow(messages, windowed, openAt);
  // A lista muda de identidade a cada render de quem a monta; pelo texto, o contexto só muda quando as pastas mudam.
  const rootKey = JSON.stringify((rootList ?? []).filter(Boolean));
  const roots = useMemo(() => JSON.parse(rootKey) as string[], [rootKey]);
  const preferred = useUserSettings().transcriptLevel;
  const level = chosen ?? preferred;
  // As mensagens que já existiam quando a animação passou a valer (a conversa carregada): não animam.
  const opened = useRef<ReadonlySet<string> | null>(null);
  if (animateNew && opened.current === null) opened.current = new Set(messages.map((m) => m.id));
  const openedIds = opened.current;
  const last = messages.findLast((m) => m.role === "assistant");
  // O resumo costuma ser a última resposta do agent: ela vira o cartão, sem repetir o texto.
  const place = result ? resultPlace(messages, result.text) : null;
  const placed = useMemo(() => placeByTime(messages.map((m) => m.createdAt), extras ?? []), [messages, extras]);
  const allToolImages = useMemo(() => {
    const names: string[] = [];
    for (const m of messages) {
      if (m.role === "user") continue;
      const byCall = metadataOf(m)?.toolImages;
      if (!byCall) continue;
      const seen = new Set<string>();
      for (const p of m.parts) {
        if (p.type !== "tool-call" || !byCall[p.id]) continue;
        seen.add(p.id);
        for (const img of byCall[p.id]!) names.push(img.name);
      }
      for (const [id, list] of Object.entries(byCall)) {
        if (seen.has(id)) continue;
        for (const img of list) names.push(img.name);
      }
    }
    return names;
  }, [messages]);
  const extrasAt = (index: number) => placed.get(index)?.map((item) => <li key={item.key}>{item.node}</li>);
  return (
    <AgentImageTask value={taskId ?? null}>
      <ToolImageGallery taskId={taskId} names={allToolImages}>
      <RunFolder value={runDir ?? null}>
      <ChangeRoots value={roots}>
      <MarkdownComponents value={agentMarkdownComponents}>
        <ol ref={list} className="flex flex-col gap-6" aria-label={t("transcript.label")}>
          {start > 0 ? (
            <li ref={sentinel} className="flex justify-center">
              <Button onClick={revealAll} className="text-muted-fg h-auto border-transparent bg-transparent px-2 py-1 text-xs shadow-none">
                {t("transcript.showEarlier", { count: start })}
              </Button>
            </li>
          ) : extrasAt(-1)}
          {messages.map((m, index) => index < start ? null : (
            <Fragment key={m.id}>
              <li
                data-message={m.id}
                className={cx(
                  metadataOf(m)?.terminal && "border-primary/60 border-s-2 ps-3",
                  // A última mensagem e a resposta mais recente ficam fora do `content-visibility: auto`
                  // para não atrasar o streaming, pedidos de permissão nem o `scrollIntoView` do resultado.
                  index < messages.length - 1 && m.id !== last?.id && "av-transcript-item",
                )}
              >
                {m.id === newFrom && <NewDivider />}
                {metadataOf(m)?.section && <SectionDivider section={metadataOf(m)!.section!} />}
                {metadataOf(m)?.deliveries && <DeliveryRow items={metadataOf(m)!.deliveries!} taskLabel={taskLabel} taskFace={taskFace} />}
                {metadataOf(m)?.panelFix && <PanelFixRow fix={metadataOf(m)!.panelFix!} />}
                {metadataOf(m)?.cliTurn && <CliTurnRow summary={metadataOf(m)!.cliTurn!.summary} />}
                {m.role === "assistant" && face}
                {m.role === "user" ? (
                  <UserMessage message={m} agentLink={agentLink} taskId={taskId} />
                ) : (
                  <MessageId value={m.id}><RefusedPanels value={metadataOf(m)?.panelRefused ?? null}>
                    <AssistantMessage
                      message={m}
                      running={running && m.id === last?.id}
                      arrived={openedIds !== null && !openedIds.has(m.id)}
                      animateNew={openedIds !== null}
                      level={level}
                      agentLink={agentLink}
                      taskId={taskId}
                      // Só a mensagem com pedido aberto recebe a tarefa: as outras não mudam de props e o `memo` vale.
                      // Só o turno em andamento (a última resposta) responde: pedido aberto de um turno anterior ficou sem decisão.
                      answerTask={running && taskId && m.id === last?.id && hasOpenPermission(m) ? taskId : undefined}
                      docked={permissionDock}
                      result={m.id === place?.id && !result?.reply ? { part: place.part, value: result!, whole: place.whole } : null}
                    />
                  </RefusedPanels></MessageId>
                )}
                {metadataOf(m)?.rewound && <RewoundRow files={metadataOf(m)!.rewound!.files} />}
              </li>
              {extrasAt(index)}
            </Fragment>
          ))}
          {result && !place && (
            <li>
              <MessageId value={last?.id ?? null}>
              {result.reply ? (
                <div className="flex flex-col gap-2.5">
                  <TextPart text={result.text} live={false} caret={false} busy={false} />
                  <CopyButton text={panelsAsText(result.text)} label={t("transcript.copyMessage")} className="self-start" />
                </div>
              ) : <ResultCard result={result} />}
              </MessageId>
            </li>
          )}
          {awaiting > 0 && (
            <li role="status" className="text-waiting flex items-center gap-2 text-sm">
              <HourglassIcon aria-hidden className="size-3.5 shrink-0" /> {t("transcript.awaiting", { count: awaiting })}
            </li>
          )}
          {running && messages.at(-1)?.role === "user" && !metadataOf(messages.at(-1)!)?.streaming && (
            <li role="status" className="text-muted-fg flex items-center gap-2 text-sm">
              <LoaderCircleIcon aria-hidden className="text-running size-3.5 shrink-0 animate-spin motion-reduce:animate-none" />
              <span className="av-shimmer">
                {t(messages.some((m) => m.role === "assistant") ? "transcript.replying" : "transcript.starting")}
              </span>
            </li>
          )}
        </ol>
      </MarkdownComponents>
      </ChangeRoots>
      </RunFolder>
      </ToolImageGallery>
    </AgentImageTask>
  );
}

/** Onde a conversa continuou: o que vem abaixo foi escrito no terminal, ou voltou a ser do app. */
function SectionDivider({ section }: { section: "terminal" | "app" }) {
  const { t } = useTranslation();
  const label = t(`transcript.section.${section}`);
  const Icon = section === "terminal" ? TerminalIcon : MessageSquareIcon;
  return (
    <div role="separator" aria-label={label} className="text-muted-fg mb-4 flex items-center gap-3 text-xs">
      <span aria-hidden className="border-line flex-1 border-t" />
      <span className="inline-flex items-center gap-1.5 font-medium"><Icon aria-hidden className="size-3.5" /> {label}</span>
      <span aria-hidden className="border-line flex-1 border-t" />
    </div>
  );
}

function NewDivider() {
  const { t } = useTranslation();
  return (
    <div role="separator" data-new-messages aria-label={t("conversationNav.new")} className="text-primary mb-4 flex items-center gap-3 text-xs font-medium">
      <span aria-hidden className="border-primary/50 flex-1 border-t" />
      {t("conversationNav.new")}
      <span aria-hidden className="border-primary/50 flex-1 border-t" />
    </div>
  );
}

/** Resultados de subtarefas que o daemon trouxe: uma linha que abre, nunca um balão do usuário. */
function DeliveryRow({ items, taskLabel, taskFace }: {
  items: DeliveryItem[];
  taskLabel?: (id: string) => string | undefined;
  taskFace?: (id: string) => ReactNode;
}) {
  const { t } = useTranslation();
  const name = (id: string) => taskLabel?.(id) ?? shortId(id);
  // Quem entregou: até três rostos lado a lado no lugar do ícone da caixa de entrada.
  const faces = taskFace ? [...new Set(items.map((item) => item.child))].slice(0, 3).map((id) => [id, taskFace(id)] as const).filter(([, node]) => node) : [];
  return (
    <Collapsible className="border-line mb-3 rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        {faces.length > 0 ? (
          <span className="flex shrink-0 -space-x-1.5">{faces.map(([id, node]) => <Fragment key={id}>{node}</Fragment>)}</span>
        ) : <InboxIcon aria-hidden className="size-3.5 shrink-0" />}
        <span className="min-w-0 truncate">
          {t("transcript.deliveries", { count: items.length })}
          {items.length === 1 && ` · ${name(items[0]!.child)}`}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ul className="border-line divide-line flex flex-col divide-y border-t">
          {items.map((item) => (
            <li key={item.delivery} className="flex min-w-0 flex-col gap-1.5 px-3 py-2">
              <span className="flex min-w-0 items-center gap-2 text-sm">
                {item.status ? (
                  <>
                    {taskFace?.(item.child)}
                    <StatusBadge status={item.status} className="shrink-0" />
                    <Link to="/tasks/$taskId" params={{ taskId: item.child }} search={(s) => s} className="min-w-0 truncate">
                      {name(item.child)}
                    </Link>
                    <OpenBeside id={item.child} name={name(item.child)} />
                  </>
                ) : <span className="text-muted-fg">{t("transcript.deliveryDeleted", { id: shortId(item.child) })}</span>}
              </span>
              {item.summary && <Markdown text={item.summary} className="text-muted-fg text-sm" />}
            </li>
          ))}
        </ul>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/**
 * O agent voltou a falar sem ninguém mandar mensagem: um comando em segundo plano terminou e a CLI abriu o turno
 * (ADR 0028). O aviso da CLI fica a um clique.
 */
function CliTurnRow({ summary }: { summary?: string }) {
  const { t } = useTranslation();
  if (!summary) {
    return (
      <p className="text-muted-fg mb-3 flex items-center gap-2 text-xs">
        <BellIcon aria-hidden className="size-3.5 shrink-0" /> {t("transcript.cliTurn")}
      </p>
    );
  }
  return (
    <Collapsible className="border-line mb-3 rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <BellIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="min-w-0 truncate">{t("transcript.cliTurn")}</span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="border-line border-t px-3 py-2">
          <Markdown text={summary} className="text-muted-fg text-sm" />
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** Aviso do agent-vision no meio do turno (o turno rodou sem a sessão viva, um comando foi encerrado). */
/** O daemon pediu a correção de um painel: a linha abre os problemas que o agent recebeu. */
function PanelFixRow({ fix }: { fix: { problems: string[]; attempt: number; max: number } }) {
  const { t } = useTranslation();
  return (
    <details className="text-muted-fg text-xs">
      <summary className="flex cursor-pointer items-center gap-2">
        <WrenchIcon aria-hidden className="size-3.5 shrink-0" />
        {t("agentPanel.fix", { attempt: fix.attempt, max: fix.max })}
      </summary>
      <ul className="mt-1 list-disc space-y-0.5 pl-9 wrap-anywhere">
        {fix.problems.map((problem) => <li key={problem}>{problem}</li>)}
      </ul>
    </details>
  );
}

function NoticeRow({ notice }: { notice: NoticeLine }) {
  const { t } = useTranslation();
  return (
    <p className="text-muted-fg flex items-start gap-2 text-xs">
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <span>
        <span className="text-fg/80 font-medium">{t("transcript.notice")}</span> · {notice.text}
      </span>
    </p>
  );
}

/** `shown`: o que o cartão mostra quando não é o resultado inteiro. */
function ResultCard({ result, shown }: { result: TaskResult; shown?: string }) {
  const { t } = useTranslation();
  const copy = panelsAsText(result.text);
  const title = t(result.failed ? "task.reason" : "task.result");
  return (
    <section
      id={RESULT_ID}
      aria-label={title}
      className={cx(
        "flex scroll-mt-4 flex-col gap-3 rounded-lg border p-4",
        result.failed ? "border-failed/60 bg-failed/5" : "border-completed/60 bg-completed/5",
      )}
    >
      <header className={cx("flex items-center gap-2 text-sm font-semibold", result.failed ? "text-failed" : "text-completed")}>
        {result.failed ? <XCircleIcon aria-hidden className="size-4" /> : <CheckCircle2Icon aria-hidden className="size-4" />}
        <h3>{title}</h3>
        <span className="ms-auto">
          <CopyButton text={copy} label={t(result.failed ? "task.copyReason" : "task.copyResult")} />
        </span>
      </header>
      <MessageMenu text={copy}><AgentText text={shown ?? result.text} /></MessageMenu>
    </section>
  );
}

// Mensagens antigas não mudam de identidade (`createTranscript`): o `memo` poupa o Markdown delas.
const UserMessage = memo(function UserMessage({ message, agentLink, taskId }: { message: UIMessage; agentLink?: AgentLink; taskId?: string }) {
  const text = message.parts.map((p) => (p.type === "text" ? p.content : "")).join("");
  const attachments = metadataOf(message)?.attachments ?? [];
  // Mensagem de outro agent gravada como se fosse do usuário: aparece como do agent que mandou.
  const notes = agentNotes(text);
  if (notes) {
    return (
      <div className="flex flex-col gap-2">
        {notes.map((note, i) => <AgentNoteView key={i} note={note} agentLink={agentLink} />)}
      </div>
    );
  }
  return (
    <div className="group flex flex-col items-end gap-1">
      {taskId && attachments.length > 0 && <UserAttachments taskId={taskId} attachments={attachments} />}
      {text && (
        <MessageMenu text={text}>
          <div className="av-user-bubble max-w-[85%] rounded-2xl rounded-br-md border border-[var(--av-border-subtle)] bg-[var(--av-surface,var(--ui-muted))] px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap shadow-xs">
            {text}
          </div>
        </MessageMenu>
      )}
      <div className="flex items-center gap-2">
        {metadataOf(message)?.rewindTo != null && <RewindButton seq={metadataOf(message)!.rewindTo!} />}
        {text && <MessageButtons text={text} />}
        <MessageTime message={message} />
      </div>
    </div>
  );
});

/** Horário da mensagem, discreto. */
function MessageTime({ message }: { message: UIMessage }) {
  const at = message.createdAt ? new Date(message.createdAt) : null;
  if (!at || !Number.isFinite(at.getTime())) return null;
  const iso = at.toISOString();
  return <time dateTime={iso} className="text-muted-fg text-xs tabular-nums">{timeOfDay(iso)}</time>;
}

/** Os anexos de uma mensagem do usuário. As imagens abrem no visualizador, que passa pelas outras da mensagem. */
function UserAttachments({ taskId, attachments }: { taskId: string; attachments: Attachment[] }) {
  const [open, setOpen] = useState<number | null>(null);
  const images = attachments.filter((a) => isImage(a.mime)).map((a) => a.name);
  return (
    <>
      <ul className="flex max-w-[85%] flex-wrap justify-end gap-2">
        {attachments.map((a) => (
          <AttachmentImage key={a.name} taskId={taskId} attachment={a} number={images.indexOf(a.name) + 1} onOpen={() => setOpen(images.indexOf(a.name))} />
        ))}
      </ul>
      <ImageViewer taskId={taskId} names={images} at={open} onMove={setOpen} />
    </>
  );
}

/** Arquivo anexado a um pedido: imagem em miniatura (abre o visualizador), o resto como cartão com o nome, que abre
 * numa aba nova ou, se for binário, baixa. Uma imagem que o navegador não desenha (AVIF num WebKitGTK antigo) vira o
 * cartão. */
function AttachmentImage({ taskId, attachment, number, onOpen }: { taskId: string; attachment: Attachment; /** A posição entre as imagens da mensagem. */ number: number; onOpen: () => void }) {
  const { t } = useTranslation();
  // O binário só é buscado no clique.
  const { url, type, blob } = useAttachment(taskId, attachment.name, !isDownloadOnly(attachment.mime));
  const [broken, setBroken] = useState(false);
  const label = attachmentLabel(attachment.name);
  if (isDownloadOnly(type ?? attachment.mime)) {
    return <li className="border-line bg-muted flex h-12 max-w-64 rounded-lg border text-sm"><AttachmentDownload taskId={taskId} name={attachment.name} className="px-3" /></li>;
  }
  if (!isImage(attachment.mime) || broken) {
    return (
      <li className="border-line bg-muted flex h-12 max-w-64 items-center gap-2 rounded-lg border px-3 text-sm">
        <FileTextIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        {url && canOpenInTab(type)
          ? <a href={url} target="_blank" rel="noreferrer" className="min-w-0 truncate" aria-label={t("transcript.openAttachment", { name: label })}>{label}</a>
          : <span className="min-w-0 truncate">{label}</span>}
      </li>
    );
  }
  return (
    <li className="border-line bg-muted relative size-24 overflow-hidden rounded-lg border">
      <ImageNumber number={number} />
      {url && (
        <ActionMenu target={{ kind: "image", src: url, filename: label, path: attachment.path, open: onOpen, copy: copyText }}>
          <GifImage
            src={url}
            blob={blob}
            hint={attachment.name}
            alt={label}
            compact
            onError={() => setBroken(true)}
            wrapperClassName="block size-full"
            className="size-full object-cover"
            renderTrigger={(media) => (
              <button type="button" onClick={onOpen} className="block size-full cursor-zoom-in"
                aria-label={t("transcript.viewAttachment", { name: label })} title={t("transcript.viewAttachment", { name: label })}>
                {media}
              </button>
            )}
          />
        </ActionMenu>
      )}
    </li>
  );
}

/** Nome de um agent na cor dele, com link para a sessão ou tarefa quando ela é conhecida. */
function AgentName({ name, agentLink }: { name: string; agentLink?: AgentLink }) {
  const { t } = useTranslation();
  const node = agentLink?.(name) ?? null;
  const shown = name === "coordinator" ? t("transcript.agent.coordinator") : name;
  const className = "font-semibold text-[color-mix(in_oklab,var(--chat)_75%,var(--color-fg))]";
  if (!node) return <span style={agentColor(name)} className={className}>{shown}</span>;
  return node.kind === "task"
    ? <Link to="/tasks/$taskId" params={{ taskId: node.id }} search={(s) => s} style={agentColor(name)} className={className}>{shown}</Link>
    : <Link to="/sessions/$agent/$sessionId" params={{ agent: node.agent, sessionId: node.id }} style={agentColor(name)} className={className}>{shown}</Link>;
}

function AgentAvatar({ name }: { name: string }) {
  return (
    <Avatar className="size-7 shrink-0 overflow-hidden rounded-pill" style={agentColor(name)}>
      <AvatarFallback className="flex size-7 items-center justify-center rounded-pill text-[0.65rem] leading-none font-semibold text-on-chat" style={{ background: "var(--chat)" }}>
        <span aria-hidden="true">{initials(name)}</span>
      </AvatarFallback>
    </Avatar>
  );
}

/** Mensagem de outro agent recebida nesta conversa, ou o aviso de que um teammate ficou ocioso. */
function AgentNoteView({ note, agentLink }: { note: AgentNote; agentLink?: AgentLink }) {
  const { t } = useTranslation();
  if (note.kind === "idle") {
    return (
      <p className="text-muted-fg flex items-center gap-2 text-xs" title={note.summary ?? undefined}>
        <MoonIcon aria-hidden className="size-3.5 shrink-0" />
        <span>
          <AgentName name={note.from} agentLink={agentLink} /> {t("transcript.agent.idle")}
          {note.summary && <span className="opacity-80"> · {note.summary}</span>}
        </span>
      </p>
    );
  }
  return (
    <div className="flex items-start gap-2" style={agentColor(note.from)} aria-label={t("transcript.agent.from", { name: note.from })}>
      <AgentAvatar name={note.from} />
      <div className="flex max-w-[85%] min-w-0 flex-col gap-1">
        <span className="inline-flex items-center gap-2 text-sm">
          <AgentName name={note.from} agentLink={agentLink} />
          {note.report && (
            <span className="text-completed border-completed/40 inline-flex items-center gap-1 rounded-pill border px-2 py-px text-xs">
              <FileCheckIcon aria-hidden className="size-3" /> {t("comms.handback")}
            </span>
          )}
        </span>
        <div className="rounded-2xl rounded-tl-md border border-[color-mix(in_oklab,var(--chat)_35%,transparent)] bg-[color-mix(in_oklab,var(--chat)_12%,transparent)] px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap">
          {note.encrypted ? <EncryptedText /> : note.report ? <Markdown text={note.body} /> : note.body}
        </div>
      </div>
    </div>
  );
}

/** Texto que a CLI gravou cifrado (Codex, do pai para o filho): não é erro, só não dá para ler. */
function EncryptedText() {
  const { t } = useTranslation();
  return (
    <span className="text-muted-fg inline-flex items-start gap-1.5 text-xs">
      <LockIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <span><span className="text-fg font-medium">{t("comms.encrypted")}</span> · {t("comms.encryptedHint")}</span>
    </span>
  );
}

/** O agent falou com outro agent (`SendMessage`, `send_message`, `vibe_send`, `write` em `agent://`). */
function SentMessage({ send, result, agentLink }: { send: Extract<AgentToolCall, { kind: "send" }>; result?: ToolResult; agentLink?: AgentLink }) {
  const { t } = useTranslation();
  const failed = result?.state === "error";
  return (
    <div className="flex flex-col items-end gap-1" style={agentColor(send.to)} aria-label={t("transcript.agent.to", { name: send.to })}>
      <span className="text-muted-fg inline-flex items-center gap-1.5 text-xs">
        <SendIcon aria-hidden className="size-3" />
        {t("transcript.agent.toPrefix")} <AgentName name={send.to} agentLink={agentLink} />
      </span>
      <div className={cx(
        "max-w-[85%] rounded-2xl rounded-tr-md border px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap",
        "border-[color-mix(in_oklab,var(--chat)_35%,transparent)] bg-[color-mix(in_oklab,var(--chat)_8%,transparent)]",
        failed && "border-failed/60",
      )}>
        {send.encrypted ? <EncryptedText /> : send.body}
      </div>
      {failed && <span className="text-failed text-xs">{t("transcript.agent.sendFailed")}</span>}
    </div>
  );
}

/**
 * O agent criou subagentes, teammates ou workers. Cada um que o histórico da CLI mostra vira uma linha que abre a conversa
 * dele (`SubagentPanel`); sem histórico, o trabalho dele fica aqui dentro. O pedido e o resultado ficam ao abrir.
 */
function SpawnActivity({ call, spawn, result, running, agentLink, children }: {
  call: ToolCall;
  spawn: Extract<AgentToolCall, { kind: "spawn" }>;
  result?: ToolResult;
  running: boolean;
  agentLink?: AgentLink;
  /** O que o subagente fez, quando a CLI informa. */
  children?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const scope = useSubagentScope();
  const linked = scope
    ? subagentsOf({ id: call.id, opened: openedNames(call.name, spawn.names, result), sessions: openedSessions(call.name, call.input, result) }, scope.list)
    : [];
  const rows = scope && linked.length > 0 ? linked.flatMap((subagent) => scope.rows.find((row) => row.subagent?.id === subagent.id) ?? []) : [];
  const output = typeof result?.content === "string" ? result.content : result?.content == null ? "" : JSON.stringify(result.content);
  const label = spawn.worker
    ? t("transcript.agent.createdWorker", { count: spawn.names.length })
    : call.name === "Agent" && spawn.names.length > 0
      ? t("transcript.agent.createdTeammate")
      : t("transcript.agent.createdSubagent", { count: Math.max(spawn.names.length, 1) });
  return (
    <div data-subagent={call.id} className="flex flex-col gap-1">
      <p className="flex flex-wrap items-center gap-1.5 text-sm">
        <BotIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        {label}
        {rows.length === 0 && spawn.names.map((name, i) => (
          <span key={`${i}:${name}`} style={agentColor(name)}>
            <AgentName name={name} agentLink={agentLink} />{i < spawn.names.length - 1 ? "," : ""}
          </span>
        ))}
        {rows.length === 0 && spawn.agentType && <span className="text-muted-fg font-mono text-xs">{spawn.agentType}</span>}
        {rows.length === 0 && spawn.description && <span className="text-muted-fg">· {spawn.description}</span>}
      </p>
      {rows.length > 0 ? (
        <ul aria-label={t("chat.subagentsList")} className="border-line flex flex-col rounded-lg border p-1">
          {rows.map((row) => <li key={row.key} className="min-w-0"><SubagentButton row={row} onOpen={scope!.open} /></li>)}
        </ul>
      ) : children}
      <Activity
        icon={<WrenchIcon />}
        title={t("transcript.agent.details")}
        tone={result?.state === "error" ? "error" : running && !result ? "running" : undefined}
      >
        {spawn.encrypted ? <EncryptedText /> : spawn.prompt && <Markdown text={spawn.prompt} className="text-muted-fg" />}
        {result && <CodeBlock label={t("transcript.toolOutput", { name: call.name })} value={output || t("transcript.emptyOutput")} language="ansi" error={result.state === "error"} />}
      </Activity>
    </div>
  );
}

const AssistantMessage = memo(function AssistantMessage({
  message,
  running,
  arrived,
  animateNew,
  level,
  result,
  agentLink,
  answerTask,
  docked,
  taskId,
}: {
  message: UIMessage;
  /** A tarefa que roda, quando a mensagem tem pedido de permissão aberto: o cartão responde por ela. */
  answerTask?: string;
  /** O cartão do pedido aberto está no lugar do campo; aqui, só a linha. */
  docked: boolean;
  running: boolean;
  /** A mensagem chegou com a conversa aberta: todas as partes são novas. */
  arrived: boolean;
  animateNew: boolean;
  level: TranscriptLevel;
  /** `whole`: a parte é o resultado inteiro, e não só o painel corrigido dele. */
  result: { part: number; value: TaskResult; whole: boolean } | null;
  agentLink?: AgentLink;
  /** A tarefa da conversa: as imagens das ferramentas vêm da pasta de anexos dela. */
  taskId?: string;
}) {
  const { t } = useTranslation();
  const { toolImages: imagesAt, toolDiffs: diffsAt } = useUserSettings();
  const folder = useContext(ProposalFolder);
  const movedWork = useMovedWork();
  const results = new Map<string, ToolResult>();
  for (const p of message.parts) if (p.type === "tool-result") results.set(p.toolCallId, p);
  const calls = new Set(
    message.parts.filter((p): p is ToolCall => p.type === "tool-call").map((p) => p.id),
  );
  const turn = turnOf(message);
  const streaming = metadataOf(message)?.streaming;
  const copyText = panelsAsText(messageText(message));
  // O que o turno mudou nos arquivos, num resumo só no fim do turno (ou da mensagem, quando o histórico não traz o
  // fim, como em sessões locais); só a chamada que falhou fica de fora.
  const changes = turn?.outcome || !running
    ? fileChanges(message.parts.filter((p): p is ToolCall => p.type === "tool-call")
      .map((p) => ({ name: p.name, input: p.input, failed: results.get(p.id)?.state === "error" })))
    : [];
  const { parents = {}, fullChars = {}, toolImages = {}, permissions = [], notices = [] } = metadataOf(message) ?? {};
  // As imagens de uma chamada: dentro da ferramenta ou à vista, abaixo dela (`pictures`), pela preferência.
  const imagesInside = imagesAt === "inside";
  const imageProps = (id: string) => ({ images: toolImages[id], taskId, imagesInside });
  const diffsInside = diffsAt === "inside";
  // À vista, abaixo da ferramenta (ou do bloco em que ela entrou): o diff de uma edição e as imagens.
  const pictures = (id: string, key: string, tool?: string, call?: ToolCall) => {
    const images = toolImages[id];
    const shown = !imagesInside && taskId && images?.length
      ? <ToolImages key={`pictures-${key}`} taskId={taskId} images={images} tool={tool} />
      : undefined;
    // A edição que falhou não mudou nada: fica só dentro da ferramenta. A lista de arquivos de um `file_change`
    // também: o resumo do turno já junta os arquivos, e repetir "Mudou 1 arquivo" a cada edição só polui.
    const preview = call && !diffsInside && results.get(id)?.state !== "error" ? permissionPreview(call.name, call.input, TRANSCRIPT_LINES) : null;
    const edit = preview && isEditPreview(preview) && preview.kind !== "files" ? <ToolEdit key={`edit-${key}`} preview={preview} /> : undefined;
    // O rascunho de serviço que o daemon conferiu (ADR 0032): o cartão leva ao diálogo preenchido.
    const done = results.get(id);
    const proposal = call && (taskId || folder) && isServiceProposal(call.name, call.input) && done?.state === "complete" ? proposalOf(typeof done.content === "string" ? done.content : undefined) : null;
    if (proposal) return <ServiceProposal key={`proposal-${key}`} proposal={proposal} taskId={taskId} cwd={folder} />;
    return edit && shown ? <Fragment key={`outside-${key}`}>{edit}{shown}</Fragment> : edit ?? shown;
  };
  // O pedido de permissão fica no lugar da chamada que o pediu; sem ela na mensagem, onde chegou.
  const permissionOf = new Map<string, PermissionEntry>();
  for (const p of permissions) if (p.toolUseId && calls.has(p.toolUseId)) permissionOf.set(p.toolUseId, p);
  const loose = new Map<number, PartItem[]>();
  const place = (at: number, item: PartItem) => loose.set(at, [...(loose.get(at) ?? []), item]);
  for (const p of permissions) {
    if (p.toolUseId && permissionOf.get(p.toolUseId) === p) continue;
    place(p.at, { key: `permission-${p.requestId}`, node: <PermissionBlock key={`permission-${p.requestId}`} entry={p} taskId={answerTask} attached={false} docked={docked} /> });
  }
  for (const n of notices) place(n.at, { key: `notice-${n.seq}`, node: <NoticeRow key={`notice-${n.seq}`} notice={n} /> });
  // Partes a partir desta posição chegaram depois de a mensagem aparecer na tela.
  const firstNew = useRef(arrived ? 0 : message.parts.length);
  const isNew = (index: number) => animateNew && index >= firstNew.current;
  // A resposta sendo escrita ocupa o lugar e a key do texto que vai substituí-la, para o mesmo componente
  // continuar: sem piscar nem animar de novo o que já apareceu.
  const liveText = streaming && !streaming.thinking
    ? <TextPart key={`text-${message.parts.length}`} text={streaming.text} live caret={running} busy />
    : null;

  // Cada parte vira um nó; as de trabalho (ferramentas e raciocínio) levam o que o bloco precisa contar.
  const drawn: PartItem[] = message.parts.map((part, i) => {
    // Partes não têm id próprio; texto e raciocínio só existem pela posição.
    const key = part.type === "tool-call" ? part.id : `${part.type}-${i}`;
    switch (part.type) {
      case "text":
        return {
          key,
          node: i === result?.part
            ? <ResultCard key={key} result={result.value} shown={result.whole ? undefined : part.content} />
            : <TextPart key={key} text={part.content} live={isNew(i)} caret={false} busy={false} />,
        };
      case "thinking":
        // No nível Normal o raciocínio fica de fora; continua no nível Pensamento e no Detalhado.
        if (level === "normal") return { key };
        return {
          key,
          work: { name: t("transcript.thinking"), kind: "thinking", failed: false, pending: false },
          node: (
            <Activity key={key} icon={<BrainIcon />} title={t("transcript.thinking")} compact>
              <Markdown text={part.content} className="text-muted-fg" />
            </Activity>
          ),
        };
      case "tool-call": {
        const permission = permissionOf.get(part.id);
        if (permission) {
          // Fora dos grupos de ferramentas: o cartão (ou quem decidiu) fica à vista, com a chamada logo abaixo.
          const done = results.get(part.id);
          return {
            key,
            node: (
              <PermissionBlock key={key} entry={permission} taskId={answerTask} attached docked={docked}>
                <ToolActivity call={part} result={done} running={running} fullChars={fullChars[part.id]} {...imageProps(part.id)} diffInside={diffsInside} />
              </PermissionBlock>
            ),
            pictures: pictures(part.id, key, part.name, part),
          };
        }
        const comms = agentToolCall(part.name, part.input);
        if (comms?.kind === "send") {
          return { key, node: <SentMessage key={key} send={comms} result={results.get(part.id)} agentLink={agentLink} /> };
        }
        if (comms?.kind === "spawn") {
          return { key, spawn: { call: part, spawn: comms, result: results.get(part.id) } };
        }
        const done = results.get(part.id);
        return {
          key,
          work: { name: part.name, kind: workKind(part.name), files: inputFiles(part.input), failed: done?.state === "error", pending: running && !done },
          node: <ToolActivity key={key} call={part} result={done} running={running} fullChars={fullChars[part.id]} {...imageProps(part.id)} diffInside={diffsInside} />,
          pictures: pictures(part.id, key, part.name, part),
        };
      }
      case "tool-result":
        // A saída de uma chamada aparece dentro dela; só a saída sem chamada vira linha.
        return calls.has(part.toolCallId)
          ? { key, work: "skip" }
          : {
            key,
            work: { name: t("transcript.toolResult"), kind: "other", failed: part.state === "error", pending: false },
            node: <ToolActivity key={key} result={part} running={false} {...imageProps(part.toolCallId)} />,
            pictures: pictures(part.toolCallId, key),
          };
      default:
        return { key };
    }
  });

  if (loose.size > 0) {
    const placed = drawn.flatMap((item, i) => [...(loose.get(i) ?? []), item]);
    drawn.splice(0, drawn.length, ...placed, ...(loose.get(message.parts.length) ?? []));
  }

  // O trabalho de um subagente que tem a própria tela não aparece aqui. O dos outros fica dentro do bloco que o abriu; sem
  // esse bloco na mensagem, fica solto.
  const spawns = new Set(drawn.flatMap((item) => (item.spawn ? [item.key] : [])));
  const draw = (item: PartItem): PartItem => {
    if (!item.spawn) return item;
    const own = drawn.filter((other) => other.key !== item.key && parents[other.key] === item.key).map(draw);
    const working = running && !item.spawn.result;
    return {
      key: item.key,
      node: (
        <SpawnActivity key={item.key} {...item.spawn} running={running} agentLink={agentLink}>
          {own.length > 0 && <div className="border-line ml-2 flex flex-col gap-1 border-l pl-4">{groupWork(own, working)}</div>}
        </SpawnActivity>
      ),
    };
  };
  const items = drawn.filter((item) => !spawns.has(parents[item.key] ?? "") && !movedWork(item.key, parents)).map(draw);
  const hasPendingTool = running && message.parts.some((p) => p.type === "tool-call" && !results.has(p.id));
  const showWorking = running && !turn?.outcome && !liveText && !hasPendingTool && !hasOpenPermission(message);

  return (
    <div className="group flex flex-col gap-2.5">
      {[...groupWork(items, running && !liveText), liveText]}

      {showWorking && (
        <p role="status" className="text-muted-fg flex items-center gap-2 text-sm">
          <LoaderCircleIcon aria-hidden className="text-running size-3.5 shrink-0 animate-spin motion-reduce:animate-none" />
          <span className="av-shimmer">{t("task.turn.working")}</span>
        </p>
      )}

      {level === "detailed" &&
        turn?.technical.map((line) => <TechnicalRow key={line.seq} line={line} />)}

      {level !== "detailed" &&
        // O mesmo erro pode repetir no turno (tentativas): a posição é a chave, e a lista só cresce no fim.
        turn?.errors.map((error, i) => (
          <p key={i} className="text-failed flex items-center gap-2 text-sm">
            <AlertTriangleIcon aria-hidden className="size-4 shrink-0" />
            {error}
          </p>
        ))}

      {turn?.outcome && (
        <div className="flex flex-col gap-1.5">
          <p
            className={cx(
              "flex flex-wrap items-center gap-x-2 gap-y-1 text-sm",
              turn.outcome.isError ? "text-failed" : "text-completed",
            )}
          >
            {turn.outcome.isError ? (
              <XCircleIcon aria-hidden className="size-4" />
            ) : (
              <CheckCircle2Icon aria-hidden className="size-4" />
            )}
            {t(turn.outcome.isError ? "transcript.failed" : "transcript.completed")}
            {turn.outcome.stop && <span>{t(`transcript.stop.${turn.outcome.stop}`)}</span>}
            {turn.outcome.durationMs != null && turn.outcome.durationMs > 0 && (
              <span className="text-muted-fg tabular-nums" title={t("details.reportedDuration")}>
                {elapsed(turn.outcome.durationMs)}
              </span>
            )}
            {turn.outcome.costUsd != null && (
              <span className="text-muted-fg tabular-nums">{cost(turn.outcome.costUsd)}</span>
            )}
          </p>
          <TurnChanges changes={changes} />
        </div>
      )}
      {!turn?.outcome && <TurnChanges changes={changes} />}

      {streaming?.thinking && (
        <div className="text-muted-fg flex flex-col gap-1" aria-live="polite">
          <span className="flex items-center gap-2 text-sm [&_svg]:size-4">
            <BrainIcon aria-hidden className="animate-pulse motion-reduce:animate-none" />
            {t("transcript.thinking")}
          </span>
          {level !== "normal" && <Markdown text={streaming.text} className="text-muted-fg" live />}
        </div>
      )}

      {(copyText || message.createdAt) && !streaming && (
        <div className="text-muted-fg flex items-center gap-2 opacity-70 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
          <MessageTime message={message} />
          {copyText && <MessageButtons text={copyText} />}
          {copyText && <CopyButton text={copyText} label={t("transcript.copyMessage")} />}
        </div>
      )}
    </div>
  );
});

type WorkInfo = { name: string; kind: WorkKind; files?: string[]; failed: boolean; pending: boolean };

/**
 * Os arquivos que o turno mudou, num único resumo recolhido por turno (também o do Codex, que manda um
 * `file_change` por edição): abre a lista com as linhas a mais e a menos de cada arquivo. O diff de cada edição
 * fica na chamada dela.
 */
function TurnChanges({ changes }: { changes: FileChange[] }) {
  if (changes.length === 0) return null;
  return (
    <Collapsible className="border-line rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <FilePenIcon aria-hidden className="size-3.5 shrink-0" />
        <ChangedFilesTotals changes={changes} />
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ChangedFilesList changes={changes} className="border-line border-t px-3" />
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** "Rodou 2 comandos, editou 1 arquivo": o que o bloco fez, com a primeira letra maiúscula. */
function useWorkSummary() {
  const { t } = useTranslation();
  return (calls: WorkInfo[]) => {
    const text = workCounts(calls).map(({ kind, count: n }) => t(`transcript.work.${kind}`, { count: n })).join(", ");
    return text.charAt(0).toLocaleUpperCase() + text.slice(1);
  };
}
/** Uma parte da mensagem já desenhada; `work` marca ferramentas e raciocínio ("skip": saída já mostrada). */
type PartItem = {
  key: string;
  node?: React.ReactNode;
  work?: WorkInfo | "skip";
  /** Abriu um subagente: o bloco é desenhado depois, com o trabalho dele dentro. */
  spawn?: { call: ToolCall; spawn: Extract<AgentToolCall, { kind: "spawn" }>; result?: ToolResult };
  /** Imagens que a ferramenta devolveu, à vista abaixo dela (ou do bloco em que ela entrou), mesmo fechado. */
  pictures?: React.ReactNode;
};

/**
 * Junta as partes de trabalho seguidas (duas ou mais) num [`WorkGroup`], para o texto do agent não se perder
 * entre as chamadas. `liveEnd`: a mensagem está rodando e o último bloco é o trabalho atual.
 */
function groupWork(items: PartItem[], liveEnd: boolean): React.ReactNode[] {
  const out: React.ReactNode[] = [];
  let run: (PartItem & { work: WorkInfo })[] = [];
  const flush = (live: boolean) => {
    if (run.length >= 2) {
      out.push(
        <WorkGroup key={`work-${run[0]!.key}`} calls={run.map((item) => item.work)} live={live}>
          {run.map((item) => item.node)}
        </WorkGroup>,
      );
      for (const item of run) if (item.pictures) out.push(item.pictures);
    } else {
      for (const item of run) out.push(item.node, item.pictures);
    }
    run = [];
  };
  for (const item of items) {
    if (item.work === "skip") continue;
    if (item.work) {
      run.push(item as PartItem & { work: WorkInfo });
      continue;
    }
    flush(false);
    if (item.node) out.push(item.node);
    if (item.pictures) out.push(item.pictures);
  }
  flush(liveEnd);
  return out;
}

/**
 * Bloco de chamadas de ferramenta seguidas: uma linha com o que fizeram, quais foram e quantas falharam. Fica
 * fechado (ou aberto, pela preferência "Ferramentas na conversa"); o bloco do trabalho atual abre sozinho
 * enquanto a tarefa roda. Abrir ou fechar à mão vale até sair da tela.
 */
function WorkGroup({ calls, live, children }: { calls: WorkInfo[]; live: boolean; children: React.ReactNode }) {
  const { t } = useTranslation();
  const summary = useWorkSummary();
  const { toolGroups } = useUserSettings();
  const [manual, setManual] = useState<boolean | null>(null);
  const open = manual ?? (live || toolGroups === "expanded");
  const counts = new Map<string, number>();
  for (const call of calls) counts.set(call.name, (counts.get(call.name) ?? 0) + 1);
  const names = [...counts].map(([name, n]) => (n > 1 ? `${name} ×${n}` : name)).join(" · ");
  const failed = calls.filter((call) => call.failed).length;
  const pending = calls.some((call) => call.pending);
  return (
    <Collapsible open={open} onOpenChange={(next) => setManual(next)}>
      <CollapsibleTrigger
        className="text-muted-fg hover:text-fg flex h-auto min-h-6 max-w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 py-0.5 text-left text-xs [&_svg]:size-3.5 [&_svg]:shrink-0"
      >
        <ChevronRightIcon aria-hidden className={cx("transition-transform", open && "rotate-90")} />
        <WrenchIcon aria-hidden />
        <span className="text-fg/80 shrink-0 font-medium">{summary(calls)}</span>
        <span className="min-w-0 truncate font-mono">{names}</span>
        {failed > 0 && <span className="text-failed shrink-0">{t("transcript.workGroupFailed", { count: failed })}</span>}
        {pending && <LoaderCircleIcon aria-hidden className="text-running shrink-0 animate-spin motion-reduce:animate-none" />}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="pt-1">
          <div className="border-line ml-1.5 flex flex-col gap-0.5 border-l pl-3">
            {children}
          </div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** O Markdown da resposta: o único lugar em que um bloco `spec` vira painel e um de comando ganha **Executar no terminal**. */
function AgentText(props: { text: string; live?: boolean; caret?: boolean; arriving?: boolean }) {
  return <PanelPlace value={useContext(MessageId)}><AnswerMarkdown {...props} /></PanelPlace>;
}

/** Um texto do agent; o mesmo componente serve à resposta ao vivo e ao texto gravado que a substitui. */
function TextPart({ text, live, caret, busy }: { text: string; live: boolean; caret: boolean; busy: boolean }) {
  // Uma parte já recebida só anima na entrada. O Streamdown bloqueia as ações e segue a rolagem
  // dos blocos enquanto isAnimating vale, inclusive quando já não chega texto.
  const [entered, setEntered] = useState(false);
  useEffect(() => {
    if (!live || busy) return;
    const timer = window.setTimeout(() => setEntered(true), TEXT_ENTRY_MS);
    return () => window.clearTimeout(timer);
  }, [live, busy]);
  return (
    <div aria-live={busy ? "polite" : undefined} aria-busy={busy || undefined}>
      <MessageMenu text={busy ? text : panelsAsText(text)}><AgentText text={text} live={live && (busy || !entered)} caret={caret} arriving={busy} /></MessageMenu>
    </div>
  );
}

function Activity({
  icon,
  title,
  detail,
  tone,
  compact = false,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  detail?: string;
  tone?: "running" | "error";
  /** Linha baixa e miúda: chamadas e raciocínio não competem com o texto do agent. */
  compact?: boolean;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <Collapsible>
      <CollapsibleTrigger
        className={cx(
          "text-muted-fg hover:text-fg flex h-auto max-w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 text-left [&_svg]:shrink-0",
          compact ? "min-h-6 py-0 text-xs [&_svg]:size-3.5" : "py-0.5 text-sm [&_svg]:size-4",
          tone === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      >
        {/* Erro discreto: o ícone e uma marca em vermelho; a saída do erro fica a um clique. */}
        <span aria-hidden className={cx("flex", tone === "error" && "text-failed")}>{icon}</span>
        <span className={cx("shrink-0", compact ? "text-fg/80" : "text-fg font-medium")}>{title}</span>
        {detail && <span className="min-w-0 truncate font-mono text-xs"> {detail}</span>}
        {tone === "error" && <span className="text-failed shrink-0 text-xs">{t("transcript.callFailed")}</span>}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="pt-2">
          <div className="border-line ml-2 flex flex-col gap-2 border-l pl-4">
            {children}
          </div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ToolActivity({
  call,
  result,
  running,
  fullChars,
  images,
  taskId,
  imagesInside = false,
  diffInside = true,
}: {
  call?: ToolCall;
  result?: ToolResult;
  running: boolean;
  /** Quantos caracteres a saída tinha, se foi cortada. */
  fullChars?: number;
  /** Imagens que a ferramenta devolveu; aqui dentro só com `imagesInside` (senão ficam à vista, abaixo). */
  images?: ToolImage[];
  taskId?: string;
  imagesInside?: boolean;
  /** O diff de uma edição aqui dentro; sem ele, a edição fica à vista abaixo e aqui só a saída. */
  diffInside?: boolean;
}) {
  const { t } = useTranslation();
  const name = call?.name;
  const preview = call ? permissionPreview(call.name, call.input, TRANSCRIPT_LINES) : null;
  const edit = preview && isEditPreview(preview) ? preview : null;
  const Icon = (name && TOOL_ICONS[name]) || WrenchIcon;
  const failed = result?.state === "error";
  const summary = call ? toolSummary(call.input) : "";
  const isShell = name === "Bash" || name === "shell";
  const output = typeof result?.content === "string" ? result.content : JSON.stringify(result?.content);

  return (
    <Activity
      icon={<Icon />}
      title={name ?? t("transcript.toolResult")}
      detail={summary}
      tone={failed ? "error" : running && call && !result ? "running" : undefined}
      compact
    >
      {edit ? (
        // A falha fica dentro da ferramenta, com o diff que não entrou.
        (diffInside || failed || edit.kind === "files") && <ToolEdit preview={edit} />
      ) : call && call.input != null && (
        <CodeBlock
          label={t("transcript.toolInput", { name: call.name })}
          value={isShell && summary ? summary : JSON.stringify(call.input, null, 2)}
          language={isShell ? "bash" : "json"}
        />
      )}
      {fullChars != null && <p className="text-muted-fg text-xs">{t("transcript.outputCut", { total: count(fullChars) })}</p>}
      {result ? (
        <CodeBlock
          label={name == null ? t("transcript.orphanOutput") : t("transcript.toolOutput", { name })}
          value={output || (images?.length ? t("transcript.toolImages.onlyImages", { count: images.length }) : t("transcript.emptyOutput"))}
          language="ansi"
          error={failed}
        />
      ) : (
        <p className="text-muted-fg text-xs">{t(running ? "transcript.waitingOutput" : "transcript.noOutput")}</p>
      )}
      {imagesInside && taskId && images?.length ? <ToolImages taskId={taskId} images={images} tool={name} /> : null}
    </Activity>
  );
}

function TechnicalRow({ line }: { line: TechnicalLine }) {
  const { t } = useTranslation();
  return (
    <p
      className={cx(
        "flex items-start gap-2 font-mono text-xs break-all",
        line.kind === "error" ? "text-failed" : line.kind === "stderr" ? "text-cancelled" : "text-muted-fg",
      )}
    >
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <span className="shrink-0 tabular-nums opacity-70">{timeOfDay(line.ts)}</span>
      <span>
        {line.kind === "session"
          ? line.model
            ? t("transcript.sessionStartedWithModel", { sessionId: line.sessionId, model: line.model })
            : t("transcript.sessionStarted", { sessionId: line.sessionId })
          : line.text}
      </span>
    </p>
  );
}
