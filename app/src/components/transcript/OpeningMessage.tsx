// O pedido que abriu a tarefa, quando quem escreveu foi outro agent ou um workflow: não aparece como se o usuário tivesse escrito.

import { useId, useState } from "react";
import { Link } from "@tanstack/react-router";
import type { UIMessage } from "@tanstack/ai";
import { useTranslation } from "react-i18next";
import { BracesIcon, WorkflowIcon } from "lucide-react";
import { AGENT_LABEL } from "@/api";
import { Disclosure } from "@/components/Disclosure";
import { PlainButton } from "@/components/PlainButton";
import { MessageButtons, MessageMenu } from "@/components/PluginSurfaces";
import { TaskFace } from "@/components/TaskFace";
import { type Opening, openingOf, splitData } from "@/lib/app-text";
import { isAssistantConversation } from "@/lib/assistant";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { taskName } from "@/lib/task-name";
import { messageText, metadataOf } from "@/lib/transcript";
import { validateRootSearch } from "@/router-search";
import { AGENT_BUBBLE, AGENT_NAME, AgentAvatar } from "./AgentMessages";
import { agentColor, type AgentLink, MessageTime } from "./transcript-parts";
import { UserAttachments, UserMessage } from "./UserMessage";

const LONG = 600;
const LINES = 8;

/** Um texto longo mostra o começo, e o resto a um clique. */
function Clamped({ text }: { text: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const id = useId();
  const long = text.length > LONG || text.split("\n").length > LINES;
  return (
    <>
      <div id={id} className={cx("wrap-anywhere whitespace-pre-wrap", long && !open && "line-clamp-6")}>{text}</div>
      {long && (
        <PlainButton aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)} className="text-muted-fg hover:text-fg mt-1.5 text-xs font-medium underline-offset-2 hover:underline">
          {t(open ? "transcript.opening.less" : "transcript.opening.more")}
        </PlainButton>
      )}
    </>
  );
}

function FromAgent({ message, parent, text, taskId }: { message: UIMessage; parent: string; text: string; taskId: string }) {
  const { t } = useTranslation();
  // A conversa que delegou pode ter sido apagada: sem ela, fica só o papel.
  const origin = useTask(parent).data;
  const faces = useUserSettings().agentFaces;
  const attachments = metadataOf(message)?.attachments ?? [];
  const name = !origin ? t("transcript.opening.agent") : isAssistantConversation(origin) ? t("help.title") : origin.meta?.["bot.name"] ?? AGENT_LABEL[origin.agent];
  return (
    <div className="group flex items-start gap-2" style={agentColor(name)} role="group" aria-label={t("transcript.agent.from", { name })}>
      {origin && faces ? <TaskFace task={origin} size="md" metadata /> : <AgentAvatar name={name} />}
      <div className="flex max-w-[85%] min-w-0 flex-col items-start gap-1">
        <span className="text-sm">
          {origin
            ? <Link to={conversationRoute(origin)} params={{ taskId: origin.id }} search={(s) => validateRootSearch(s)} title={taskName(origin)} className={AGENT_NAME}>{name}</Link>
            : <span className={AGENT_NAME}>{name}</span>}
          <span className="text-muted-fg">, {t("transcript.opening.delegated")}</span>
        </span>
        {attachments.length > 0 && <UserAttachments taskId={taskId} attachments={attachments} className="max-w-full" />}
        <MessageMenu text={text}><div className={AGENT_BUBBLE}><Clamped text={text} /></div></MessageMenu>
        <div className="flex items-center gap-2"><MessageTime message={message} /><MessageButtons text={text} /></div>
      </div>
    </div>
  );
}

/** O JSON com uma linha por campo; o que não é JSON fica como veio. */
function pretty(text: string): string {
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return text;
  }
}

function FromWorkflow({ message, opening, text, taskId }: { message: UIMessage; opening: Extract<Opening, { kind: "workflow" }>; text: string; taskId: string }) {
  const { t } = useTranslation();
  const attachments = metadataOf(message)?.attachments ?? [];
  const title = [opening.name, opening.step].filter(Boolean).join(" · ");
  return (
    <div className="group flex flex-col gap-1">
      {attachments.length > 0 && <UserAttachments taskId={taskId} attachments={attachments} className="max-w-full" />}
      <Disclosure className="border-line rounded-lg border text-sm" triggerClassName="text-muted-fg hover:text-fg px-3 py-2 text-xs font-normal" summary={<>
          <WorkflowIcon aria-hidden className="size-3.5 shrink-0" />
          <span className="min-w-0 truncate"><span className="text-fg/80 font-medium">{t(opening.review ? "transcript.opening.review" : "transcript.opening.step")}</span>{title && ` · ${title}`}</span>
        </>}>
        <div className="border-line flex flex-col gap-2 border-t px-3 py-2">
          {splitData(text).map((part, i) => part.data ? (
            <Disclosure key={i} className="border-line rounded-md border" triggerClassName="text-muted-fg px-2 py-1 text-xs font-normal" summary={<><BracesIcon aria-hidden className="size-3.5 shrink-0" />{t("transcript.opening.data")}</>}>
              <pre className="border-line max-h-80 overflow-auto border-t p-2 text-xs wrap-anywhere whitespace-pre-wrap">{pretty(part.text)}</pre>
            </Disclosure>
          ) : <p key={i} className="wrap-anywhere whitespace-pre-wrap">{part.text.trim()}</p>)}
          <Link to="/workflows" search={(s) => ({ ...validateRootSearch(s), tab: "runs", run: opening.run })} className="self-start text-xs">{t("transcript.opening.run")}</Link>
        </div>
      </Disclosure>
      <div className="flex items-center gap-2"><MessageTime message={message} /><MessageButtons text={text} /></div>
    </div>
  );
}

/** A primeira mensagem da conversa. Só ela lê a tarefa: as outras não se refazem quando a tarefa muda. */
export function OpeningMessage({ message, agentLink, taskId }: { message: UIMessage; agentLink?: AgentLink; taskId: string }) {
  const task = useTask(taskId).data;
  const text = messageText(message);
  const opening = task && !metadataOf(message)?.author ? openingOf(task, text) : null;
  if (opening?.kind === "agent") return <FromAgent message={message} parent={opening.parent} text={text} taskId={taskId} />;
  if (opening) return <FromWorkflow message={message} opening={opening} text={text} taskId={taskId} />;
  return <UserMessage message={message} agentLink={agentLink} taskId={taskId} />;
}
