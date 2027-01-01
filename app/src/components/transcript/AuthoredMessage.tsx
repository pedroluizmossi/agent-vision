// A mensagem que o assistente ou um bot escreveu a esta conversa, com ou sem o clique do usuário (ADR 0114).

import type { UIMessage } from "@tanstack/ai";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { MessageAuthor } from "@/bindings/core";
import { daemonNote } from "@/lib/daemon-notes";
import { conversationRoute } from "@/lib/chats";
import { useTask } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { metadataOf } from "@/lib/transcript";
import { MessageButtons, MessageMenu } from "@/components/PluginSurfaces";
import { RewindButton } from "@/components/RewindMessage";
import { TaskFace } from "@/components/TaskFace";
import { AgentAvatar, AGENT_BUBBLE, AGENT_NAME } from "./AgentMessages";
import { agentColor, MessageTime } from "./transcript-parts";

export function AuthoredMessage({ message, author, text }: { message: UIMessage; author: MessageAuthor; text: string }) {
  const { t } = useTranslation();
  // A conversa de origem pode ter sido apagada: sem ela, fica só o nome.
  const origin = useTask(author.task).data;
  const faces = useUserSettings().agentFaces;
  const meta = metadataOf(message);
  // A resposta que ele levou a uma pergunta do agent: a pergunta fica como citação, como na do usuário.
  const answer = daemonNote(text);
  const own = answer?.note === "answer" ? answer.text : text;
  const how = author.approved ? t("transcript.author.approved") : meta?.from ? t("transcript.fromParent") : null;
  return (
    <div className="group flex items-start gap-2" style={agentColor(author.name)} role="group" aria-label={t("transcript.agent.from", { name: author.name })}>
      {origin && faces ? <TaskFace task={origin} size="md" metadata /> : <AgentAvatar name={author.name} />}
      <div className="flex max-w-[85%] min-w-0 flex-col items-start gap-1">
        <span className="text-sm">
          {origin
            ? <Link to={conversationRoute(origin)} params={{ taskId: origin.id }} title={t("transcript.author.open")} className={AGENT_NAME}>{author.name}</Link>
            : <span className={AGENT_NAME}>{author.name}</span>}
          {how && <span className="text-muted-fg">, {how}</span>}
        </span>
        <MessageMenu text={own}>
          <div className={AGENT_BUBBLE}>
            {answer?.question && <blockquote className="border-primary text-muted-fg mb-1.5 border-s-2 ps-2 text-xs wrap-anywhere">{answer.question}</blockquote>}
            {own}
          </div>
        </MessageMenu>
        <div className="flex items-center gap-2">
          <MessageTime message={message} />
          <MessageButtons text={own} />
          {meta?.rewindTo != null && <RewindButton seq={meta.rewindTo} />}
        </div>
      </div>
    </div>
  );
}
