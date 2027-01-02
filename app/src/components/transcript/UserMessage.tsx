// A mensagem que abre um turno: o balão do usuário ou, quando foi outro que pediu, a forma de quem pediu.

import { memo } from "react";
import type { UIMessage } from "@tanstack/ai";
import { MessageButtons, MessageMenu } from "@/components/PluginSurfaces";
import { RewindButton } from "@/components/RewindMessage";
import { readMessage } from "@/lib/message";
import { metadataOf } from "@/lib/transcript";
import { type AgentLink, MessageTime } from "./transcript-parts";
import { AgentNoteView } from "./AgentMessages";
import { AuthoredMessage } from "./AuthoredMessage";
import { PartCards } from "./PartCard";
import { Question } from "./Question";
import { OutcomeRow } from "./rows";
import { ScreenLink } from "./ScreenLink";
import { FromAgent, FromSource } from "./SourcedMessage";
import { UserAttachments } from "./UserAttachments";

// Mensagens antigas não mudam de identidade (`createTranscript`): o `memo` poupa o Markdown delas.
export const UserMessage = memo(function UserMessage({ message, agentLink, taskId, opening = false }: {
  message: UIMessage;
  agentLink?: AgentLink;
  taskId?: string;
  /** É o pedido que abriu a tarefa. */
  opening?: boolean;
}) {
  const read = readMessage(message);
  const { text, origin, author, from, notice, notes, answer, screen, cards } = read;
  if (author) return <AuthoredMessage message={message} author={author} read={read} />;
  if (notice) {
    return (
      <div className="flex flex-col gap-1">
        <OutcomeRow note={notice.kind} subject={notice.subject} text={text} />
        <PartCards cards={cards} className="max-w-full items-start" />
      </div>
    );
  }
  // Mensagem de outro agent gravada pela CLI como se fosse do usuário: aparece como do agent que mandou.
  if (notes.length > 0 && !text.trim()) {
    return (
      <div className="flex flex-col gap-2">
        {notes.map((note, i) => <AgentNoteView key={i} note={note} agentLink={agentLink} />)}
        <PartCards cards={cards} className="max-w-full items-start" />
      </div>
    );
  }
  if (origin === "agent" || from) return <FromAgent message={message} read={read} taskId={taskId} opening={opening} />;
  // Uma origem que esta versão não conhece (`other`) aparece como a ausente: sem dizer de quem é.
  if (origin && origin !== "user" && origin !== "other") return <FromSource message={message} read={read} origin={origin} taskId={taskId} opening={opening} />;
  const { attachments = [], rewindTo } = metadataOf(message) ?? {};
  return (
    <div className="group flex flex-col items-end gap-1">
      {taskId && attachments.length > 0 && <UserAttachments taskId={taskId} attachments={attachments} />}
      {(text || answer) && (
        <MessageMenu text={text}>
          <div className="av-user-bubble max-w-[85%] rounded-2xl rounded-br-md border border-[var(--av-border-subtle)] bg-[var(--av-surface,var(--ui-muted))] px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap shadow-xs">
            <Question answer={answer} />
            {text}
          </div>
        </MessageMenu>
      )}
      {notes.map((note, i) => <AgentNoteView key={i} note={note} agentLink={agentLink} />)}
      <PartCards cards={cards} />
      {screen && <ScreenLink screen={screen} />}
      <div className="flex items-center gap-2">
        {rewindTo != null && <RewindButton seq={rewindTo} />}
        {text && <MessageButtons text={text} />}
        <MessageTime message={message} />
      </div>
    </div>
  );
});
