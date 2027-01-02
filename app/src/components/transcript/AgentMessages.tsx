// Conversa entre agents: notas recebidas, mensagens enviadas e subagents abertos.

import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { BotIcon, FileCheckIcon, LockIcon, MoonIcon, SendIcon, WrenchIcon } from "lucide-react";
import { Avatar, AvatarFallback } from "@ui-sdk/react/avatar";
import type { AgentToolCall } from "@/lib/agent-messages";
import type { PartOf } from "@/lib/message";
import { subagentsOf } from "@/lib/cli-subagents";
import { openedNames, openedSessions } from "@/lib/subagents";
import { SubagentButton, useSubagentScope } from "@/components/SubagentScope";
import { initials } from "@/lib/comms";
import { cx } from "@/lib/cx";
import { CodeBlock, Markdown } from "@/components/Content";
import { agentColor, type AgentLink, type ToolCall, type ToolResult } from "./transcript-parts";
import { Activity } from "./Activity";

/** O nome e o balão de outro agent, na cor dele (`--chat`). */
export const AGENT_NAME = "font-semibold text-[color-mix(in_oklab,var(--chat)_75%,var(--color-fg))]";
export const AGENT_BUBBLE = "rounded-2xl rounded-tl-md border border-[color-mix(in_oklab,var(--chat)_35%,transparent)] bg-[color-mix(in_oklab,var(--chat)_12%,transparent)] px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap";

/** Nome de um agent na cor dele, com link para a sessão ou tarefa quando ela é conhecida. */
function AgentName({ name, agentLink }: { name: string; agentLink?: AgentLink }) {
  const { t } = useTranslation();
  const node = agentLink?.(name) ?? null;
  const shown = name === "coordinator" ? t("transcript.agent.coordinator") : name;
  const className = AGENT_NAME;
  if (!node) return <span style={agentColor(name)} className={className}>{shown}</span>;
  return node.kind === "task"
    ? <Link to="/tasks/$taskId" params={{ taskId: node.id }} search={(s) => s} style={agentColor(name)} className={className}>{shown}</Link>
    : <Link to="/sessions/$agent/$sessionId" params={{ agent: node.agent, sessionId: node.id }} style={agentColor(name)} className={className}>{shown}</Link>;
}

export function AgentAvatar({ name }: { name: string }) {
  return (
    <Avatar className="size-7 shrink-0 overflow-hidden rounded-pill" style={agentColor(name)}>
      <AvatarFallback className="flex size-7 items-center justify-center rounded-pill text-[0.65rem] leading-none font-semibold text-on-chat" style={{ background: "var(--chat)" }}>
        <span aria-hidden="true">{initials(name)}</span>
      </AvatarFallback>
    </Avatar>
  );
}

/** Mensagem de outro agent recebida nesta conversa, ou o aviso de que um teammate ficou ocioso. */
export function AgentNoteView({ note, agentLink }: { note: PartOf<"agent_note">; agentLink?: AgentLink }) {
  const { t } = useTranslation();
  if (note.idle) {
    return (
      <p className="text-muted-fg flex items-center gap-2 text-xs" title={note.body || undefined}>
        <MoonIcon aria-hidden className="size-3.5 shrink-0" />
        <span>
          <AgentName name={note.from} agentLink={agentLink} /> {t("transcript.agent.idle")}
          {note.body && <span className="opacity-80"> · {note.body}</span>}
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
        <div className={AGENT_BUBBLE}>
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
export function SentMessage({ send, result, agentLink }: { send: Extract<AgentToolCall, { kind: "send" }>; result?: ToolResult; agentLink?: AgentLink }) {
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
export function SpawnActivity({ call, spawn, result, running, agentLink, children }: {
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
