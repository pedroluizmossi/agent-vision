import { memo, useRef, type CSSProperties } from "react";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import {
  AlertTriangleIcon,
  BotIcon,
  BrainIcon,
  FileCheckIcon,
  FileTextIcon,
  LockIcon,
  MoonIcon,
  SendIcon,
  CheckCircle2Icon,
  FilePenIcon,
  GlobeIcon,
  InfoIcon,
  TerminalIcon,
  WrenchIcon,
  XCircleIcon,
} from "lucide-react";
import { Avatar, AvatarFallback } from "@ui-sdk/react/avatar";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { NodeRef } from "@/api";
import { agentNotes, agentToolCall, type AgentNote, type AgentToolCall } from "@/lib/agent-messages";
import { initials, participantColor } from "@/lib/comms";
import { cx } from "@/lib/cx";
import { cost, timeOfDay, toolSummary } from "@/lib/format";
import { attachmentLabel, isImage, useAttachmentUrl } from "@/lib/attachments";
import { messageText, metadataOf, turnOf, type TechnicalLine } from "@/lib/transcript";
import type { Attachment } from "@/api";
import { CodeBlock, Markdown } from "./Content";
import { CopyButton } from "./CopyButton";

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

/** Resultado (ou motivo da falha) de uma tarefa encerrada, mostrado em destaque no fim da conversa. */
export type TaskResult = { text: string; failed: boolean };

export const RESULT_ID = "task-result";

interface Props {
  messages: ReadonlyArray<UIMessage>;
  running: boolean;
  showTechnical: boolean;
  result?: TaskResult | null;
  /** Sessão ou tarefa de um agent pelo nome que as mensagens usam (`delta`, `team-lead`), para virar link. */
  agentLink?: AgentLink;
  /** Tarefa dona da conversa, para mostrar os anexos dos pedidos. */
  taskId?: string;
  /**
   * Anima o texto que chega com a conversa aberta (`lib/text-motion.ts`). O que já estava na tela ao abrir
   * aparece parado. Padrão: ligado.
   */
  animateNew?: boolean;
}

type AgentLink = (name: string) => NodeRef | null;

/** Cor do agent pelo nome, a mesma da aba Comunicação. */
const agentColor = (name: string) => ({ "--chat": participantColor(name) }) as CSSProperties;

const normalize = (text: string) => text.replace(/\s+/g, " ").trim();

export function Transcript({ messages, running, showTechnical, result, agentLink, taskId, animateNew = true }: Props) {
  const { t } = useTranslation();
  // As mensagens que já existiam quando a animação passou a valer (a conversa carregada): não animam.
  const opened = useRef<ReadonlySet<string> | null>(null);
  if (animateNew && opened.current === null) opened.current = new Set(messages.map((m) => m.id));
  const openedIds = opened.current;
  const last = messages.findLast((m) => m.role === "assistant");
  // O resumo costuma ser a última resposta do agent: ela vira o cartão, sem repetir o texto.
  const resultPart = result && last
    ? last.parts.findLastIndex((p) => p.type === "text" && normalize(p.content) === normalize(result.text))
    : -1;
  return (
    <ol className="flex flex-col gap-5" aria-label={t("transcript.label")}>
      {messages.map((m) => (
        <li key={m.id}>
          {m.role === "user" ? (
            <UserMessage message={m} agentLink={agentLink} taskId={taskId} />
          ) : (
            <AssistantMessage
              message={m}
              running={running && m.id === last?.id}
              arrived={openedIds !== null && !openedIds.has(m.id)}
              animateNew={openedIds !== null}
              showTechnical={showTechnical}
              agentLink={agentLink}
              result={m.id === last?.id && resultPart >= 0 ? { part: resultPart, value: result! } : null}
            />
          )}
        </li>
      ))}
      {result && resultPart < 0 && (
        <li>
          <ResultCard result={result} />
        </li>
      )}
      {running && messages.at(-1)?.role === "user" && !metadataOf(messages.at(-1)!)?.streaming && (
        <li className="text-running text-sm">{t("transcript.starting")}</li>
      )}
    </ol>
  );
}

function ResultCard({ result }: { result: TaskResult }) {
  const { t } = useTranslation();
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
          <CopyButton text={result.text} label={t(result.failed ? "task.copyReason" : "task.copyResult")} />
        </span>
      </header>
      <Markdown text={result.text} />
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
      {taskId && attachments.length > 0 && (
        <ul className="flex max-w-[85%] flex-wrap justify-end gap-2">
          {attachments.map((a) => <AttachmentImage key={a.name} taskId={taskId} attachment={a} />)}
        </ul>
      )}
      {text && (
        <div className="bg-muted max-w-[85%] rounded-2xl rounded-br-md px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap">
          {text}
        </div>
      )}
      <MessageTime message={message} />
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

/** Arquivo anexado a um pedido: imagem em miniatura, o resto como cartão com o nome. Abre numa aba nova. */
function AttachmentImage({ taskId, attachment }: { taskId: string; attachment: Attachment }) {
  const { t } = useTranslation();
  const url = useAttachmentUrl(taskId, attachment.name);
  const label = attachmentLabel(attachment.name);
  if (!isImage(attachment.mime)) {
    return (
      <li className="border-line bg-muted flex h-12 max-w-64 items-center gap-2 rounded-lg border px-3 text-sm">
        <FileTextIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        {url
          ? <a href={url} target="_blank" rel="noreferrer" className="min-w-0 truncate" aria-label={t("transcript.openAttachment", { name: label })}>{label}</a>
          : <span className="min-w-0 truncate">{label}</span>}
      </li>
    );
  }
  return (
    <li className="border-line bg-muted size-24 overflow-hidden rounded-lg border">
      {url && (
        <a href={url} target="_blank" rel="noreferrer" aria-label={t("transcript.openAttachment", { name: label })}>
          <img src={url} alt={label} className="size-full object-cover" />
        </a>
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
      <AvatarFallback className="flex size-7 items-center justify-center rounded-pill text-[0.65rem] leading-none font-semibold text-white" style={{ background: "var(--chat)" }}>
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

/** O agent criou subagentes, teammates ou workers. O pedido e o resultado ficam ao abrir. */
function SpawnActivity({ call, spawn, result, running, agentLink }: {
  call: ToolCall;
  spawn: Extract<AgentToolCall, { kind: "spawn" }>;
  result?: ToolResult;
  running: boolean;
  agentLink?: AgentLink;
}) {
  const { t } = useTranslation();
  const output = typeof result?.content === "string" ? result.content : result?.content == null ? "" : JSON.stringify(result.content);
  const label = spawn.worker
    ? t("transcript.agent.createdWorker", { count: spawn.names.length })
    : call.name === "Agent" && spawn.names.length > 0
      ? t("transcript.agent.createdTeammate")
      : t("transcript.agent.createdSubagent", { count: Math.max(spawn.names.length, 1) });
  return (
    <div className="flex flex-col gap-1">
      <p className="flex flex-wrap items-center gap-1.5 text-sm">
        <BotIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        {label}
        {spawn.names.map((name, i) => (
          <span key={`${i}:${name}`} style={agentColor(name)}>
            <AgentName name={name} agentLink={agentLink} />{i < spawn.names.length - 1 ? "," : ""}
          </span>
        ))}
        {spawn.agentType && <span className="text-muted-fg font-mono text-xs">{spawn.agentType}</span>}
        {spawn.description && <span className="text-muted-fg">· {spawn.description}</span>}
      </p>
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
  showTechnical,
  result,
  agentLink,
}: {
  message: UIMessage;
  running: boolean;
  /** A mensagem chegou com a conversa aberta: todas as partes são novas. */
  arrived: boolean;
  animateNew: boolean;
  showTechnical: boolean;
  result: { part: number; value: TaskResult } | null;
  agentLink?: AgentLink;
}) {
  const { t } = useTranslation();
  const results = new Map<string, ToolResult>();
  for (const p of message.parts) if (p.type === "tool-result") results.set(p.toolCallId, p);
  const calls = new Set(
    message.parts.filter((p): p is ToolCall => p.type === "tool-call").map((p) => p.id),
  );
  const turn = turnOf(message);
  const streaming = metadataOf(message)?.streaming;
  const copyText = messageText(message);
  // Partes a partir desta posição chegaram depois de a mensagem aparecer na tela.
  const firstNew = useRef(arrived ? 0 : message.parts.length);
  const isNew = (index: number) => animateNew && index >= firstNew.current;
  // A resposta sendo escrita ocupa o lugar e a key do texto que vai substituí-la, para o mesmo componente
  // continuar: sem piscar nem animar de novo o que já apareceu.
  const liveText = streaming && !streaming.thinking
    ? <TextPart key={`text-${message.parts.length}`} text={streaming.text} live caret={running} busy />
    : null;

  return (
    <div className="group flex flex-col gap-2.5">
      {[...message.parts.map((part, i) => {
        // Partes não têm id próprio; texto e raciocínio só existem pela posição.
        const key = part.type === "tool-call" ? part.id : `${part.type}-${i}`;
        switch (part.type) {
          case "text":
            return i === result?.part
              ? <ResultCard key={key} result={result.value} />
              : <TextPart key={key} text={part.content} live={isNew(i)} caret={false} busy={false} />;
          case "thinking":
            return (
              <Activity key={key} icon={<BrainIcon />} title={t("transcript.thinking")}>
                <Markdown text={part.content} className="text-muted-fg" />
              </Activity>
            );
          case "tool-call": {
            const comms = agentToolCall(part.name, part.input);
            if (comms?.kind === "send") {
              return <SentMessage key={key} send={comms} result={results.get(part.id)} agentLink={agentLink} />;
            }
            if (comms?.kind === "spawn") {
              return <SpawnActivity key={key} call={part} spawn={comms} result={results.get(part.id)} running={running} agentLink={agentLink} />;
            }
            return (
              <ToolActivity key={key} call={part} result={results.get(part.id)} running={running} />
            );
          }
          case "tool-result":
            return calls.has(part.toolCallId) ? null : (
              <ToolActivity key={key} result={part} running={false} />
            );
          default:
            return null;
        }
      }), liveText]}

      {showTechnical &&
        turn?.technical.map((line) => <TechnicalRow key={line.seq} line={line} />)}

      {!showTechnical &&
        turn?.errors.map((error) => (
          <p key={error} className="text-failed flex items-center gap-2 text-sm">
            <AlertTriangleIcon className="size-4 shrink-0" />
            {error}
          </p>
        ))}

      {turn?.outcome && (
        <p
          className={cx(
            "flex items-center gap-2 text-sm",
            turn.outcome.isError ? "text-failed" : "text-completed",
          )}
        >
          {turn.outcome.isError ? (
            <XCircleIcon className="size-4" />
          ) : (
            <CheckCircle2Icon className="size-4" />
          )}
          {t(turn.outcome.isError ? "transcript.failed" : "transcript.completed")}
          {turn.outcome.costUsd != null && (
            <span className="text-muted-fg tabular-nums">{cost(turn.outcome.costUsd)}</span>
          )}
        </p>
      )}

      {streaming?.thinking && (
        <div className="text-muted-fg flex flex-col gap-1" aria-live="polite">
          <span className="flex items-center gap-2 text-sm [&_svg]:size-4">
            <BrainIcon aria-hidden className="animate-pulse motion-reduce:animate-none" />
            {t("transcript.thinking")}
          </span>
          <Markdown text={streaming.text} className="text-muted-fg" live />
        </div>
      )}

      {(copyText || message.createdAt) && !streaming && (
        <div className="text-muted-fg flex items-center gap-2 opacity-70 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
          <MessageTime message={message} />
          {copyText && <CopyButton text={copyText} label={t("transcript.copyMessage")} />}
        </div>
      )}
    </div>
  );
});

/** Um texto do agent; o mesmo componente serve à resposta ao vivo e ao texto gravado que a substitui. */
function TextPart({ text, live, caret, busy }: { text: string; live: boolean; caret: boolean; busy: boolean }) {
  return (
    <div aria-live={busy ? "polite" : undefined} aria-busy={busy || undefined}>
      <Markdown text={text} live={live} caret={caret} />
    </div>
  );
}

function Activity({
  icon,
  title,
  detail,
  tone,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  detail?: string;
  tone?: "running" | "error";
  children: React.ReactNode;
}) {
  return (
    <Collapsible>
      <CollapsibleTrigger
        className={cx(
          "flex h-auto max-w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 py-0.5 text-left text-sm [&_svg]:size-4 [&_svg]:shrink-0",
          tone === "error" ? "text-failed" : "text-muted-fg hover:text-fg",
          tone === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      >
        {icon}
        <span className="text-fg font-medium">{title}</span>
        {detail && <span className="min-w-0 truncate font-mono text-xs"> {detail}</span>}
      </CollapsibleTrigger>
      <CollapsiblePanel className="border-line mt-2 ml-2 flex flex-col gap-2 border-l pl-4">
        {children}
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ToolActivity({
  call,
  result,
  running,
}: {
  call?: ToolCall;
  result?: ToolResult;
  running: boolean;
}) {
  const { t } = useTranslation();
  const name = call?.name;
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
    >
      {call && call.input != null && (
        <CodeBlock
          label={t("transcript.toolInput", { name: call.name })}
          value={isShell && summary ? summary : JSON.stringify(call.input, null, 2)}
          language={isShell ? "bash" : "json"}
        />
      )}
      {result ? (
        <CodeBlock
          label={name == null ? t("transcript.orphanOutput") : t("transcript.toolOutput", { name })}
          value={output || t("transcript.emptyOutput")}
          language="ansi"
          error={failed}
        />
      ) : (
        <p className="text-muted-fg text-xs">{t(running ? "transcript.waitingOutput" : "transcript.noOutput")}</p>
      )}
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
      <InfoIcon className="mt-0.5 size-3.5 shrink-0" />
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
