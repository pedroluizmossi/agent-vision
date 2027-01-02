// A mensagem que o assistente ou um bot escreveu a esta conversa, com ou sem o clique do usuário (ADR 0114).

import type { UIMessage } from "@tanstack/ai";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { MessageAuthor } from "@/bindings/core";
import type { ReadMessage } from "@/lib/message";
import { conversationRoute } from "@/lib/chats";
import { useTask } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { metadataOf } from "@/lib/transcript";
import { MessageButtons, MessageMenu } from "@/components/PluginSurfaces";
import { RewindButton } from "@/components/RewindMessage";
import { TaskFace } from "@/components/TaskFace";
import { AgentAvatar, AGENT_BUBBLE, AGENT_NAME } from "./AgentMessages";
import { PartCards } from "./PartCard";
import { Question } from "./Question";
import { agentColor, MessageTime } from "./transcript-parts";

export function AuthoredMessage({ message, author, read: { text, answer, cards } }: { message: UIMessage; author: MessageAuthor; read: ReadMessage }) {
  const { t } = useTranslation();
  // A conversa de origem pode ter sido apagada: sem ela, fica só o nome.
  const origin = useTask(author.task).data;
  const faces = useUserSettings().agentFaces;
  const meta = metadataOf(message);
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
        {(text || answer) && <MessageMenu text={text}><div className={AGENT_BUBBLE}><Question answer={answer} />{text}</div></MessageMenu>}
        <PartCards cards={cards} className="max-w-full items-start" />
        <div className="flex items-center gap-2">
          <MessageTime message={message} />
          {text && <MessageButtons text={text} />}
          {meta?.rewindTo != null && <RewindButton seq={meta.rewindTo} />}
        </div>
      </div>
    </div>
  );
}
