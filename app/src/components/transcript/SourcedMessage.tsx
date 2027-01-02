// O pedido que não foi o usuário que escreveu: de outro agent, de um workflow, de uma automação, de um plugin ou do próprio agent-vision.

import { useId, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { UIMessage } from "@tanstack/ai";
import { useTranslation } from "react-i18next";
import { BracesIcon, CalendarClockIcon, InfoIcon, PuzzleIcon, WorkflowIcon, type LucideIcon } from "lucide-react";
import { AGENT_LABEL, type Task } from "@/api";
import type { MessageOrigin } from "@/bindings/core";
import { Disclosure } from "@/components/Disclosure";
import { PlainButton } from "@/components/PlainButton";
import { MessageButtons, MessageMenu } from "@/components/PluginSurfaces";
import { RewindButton } from "@/components/RewindMessage";
import { TaskFace } from "@/components/TaskFace";
import { isAssistantConversation } from "@/lib/assistant";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { messageSummary, type ReadMessage } from "@/lib/message";
import { usePlugins } from "@/lib/plugins";
import { useUserSettings } from "@/lib/settings-context";
import { taskName } from "@/lib/task-name";
import { metadataOf } from "@/lib/transcript";
import { splitData } from "@/lib/workflow-data";
import { WORKFLOW_NAME_META, WORKFLOW_RUN_META } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";
import { AGENT_BUBBLE, AGENT_NAME, AgentAvatar } from "./AgentMessages";
import { PartCards } from "./PartCard";
import { Question } from "./Question";
import { agentColor, MessageTime } from "./transcript-parts";
import { UserAttachments } from "./UserAttachments";

interface Props {
  message: UIMessage;
  read: ReadMessage;
  taskId?: string;
  opening: boolean;
}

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

/** O que toda mensagem dessas tem embaixo. */
function Foot({ message, text }: { message: UIMessage; text: string }) {
  const rewindTo = metadataOf(message)?.rewindTo;
  return (
    <div className="flex items-center gap-2">
      <MessageTime message={message} />
      {text && <MessageButtons text={text} />}
      {rewindTo != null && <RewindButton seq={rewindTo} />}
    </div>
  );
}

function Attachments({ message, taskId }: { message: UIMessage; taskId?: string }) {
  const attachments = metadataOf(message)?.attachments ?? [];
  return taskId && attachments.length > 0 ? <UserAttachments taskId={taskId} attachments={attachments} className="max-w-full" /> : null;
}

export function FromAgent({ message, read, taskId, opening }: Props) {
  const { t } = useTranslation();
  const task = useTask(taskId ?? "").data;
  // A conversa que delegou pode ter sido apagada: sem ela, fica só o papel.
  const origin = useTask(read.from ?? task?.parent_id ?? "").data;
  const faces = useUserSettings().agentFaces;
  const name = !origin ? t("transcript.opening.agent") : isAssistantConversation(origin) ? t("help.title") : origin.meta?.["bot.name"] ?? AGENT_LABEL[origin.agent];
  return (
    <div className="group flex items-start gap-2" style={agentColor(name)} role="group" aria-label={t("transcript.agent.from", { name })}>
      {origin && faces ? <TaskFace task={origin} size="md" metadata /> : <AgentAvatar name={name} />}
      <div className="flex max-w-[85%] min-w-0 flex-col items-start gap-1">
        <span className="text-sm">
          {origin
            ? <Link to={conversationRoute(origin)} params={{ taskId: origin.id }} search={(s) => validateRootSearch(s)} title={taskName(origin)} className={AGENT_NAME}>{name}</Link>
            : <span className={AGENT_NAME}>{name}</span>}
          {(opening || read.from) && <span className="text-muted-fg">, {t(opening ? "transcript.opening.delegated" : "transcript.fromParent")}</span>}
        </span>
        <Attachments message={message} taskId={taskId} />
        {(read.text || read.answer) && <MessageMenu text={read.text}><div className={AGENT_BUBBLE}><Question answer={read.answer} /><Clamped text={read.text} /></div></MessageMenu>}
        <PartCards cards={read.cards} className="max-w-full items-start" />
        <Foot message={message} text={read.text} />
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

/** O pedido de um passo, com o que entrou no lugar das referências à parte. */
function StepText({ text, run }: { text: string; run?: string }) {
  const { t } = useTranslation();
  return (
    <>
      {splitData(text).map((part, i) => part.data ? (
        <Disclosure key={i} className="border-line rounded-md border" triggerClassName="text-muted-fg px-2 py-1 text-xs font-normal" summary={<><BracesIcon aria-hidden className="size-3.5 shrink-0" />{t("transcript.opening.data")}</>}>
          <pre className="border-line max-h-80 overflow-auto border-t p-2 text-xs wrap-anywhere whitespace-pre-wrap">{pretty(part.text)}</pre>
        </Disclosure>
      ) : <p key={i} className="wrap-anywhere whitespace-pre-wrap">{part.text.trim()}</p>)}
      {run && <Link to="/workflows" search={(s) => ({ ...validateRootSearch(s), tab: "runs", run })} className="self-start text-xs">{t("transcript.opening.run")}</Link>}
    </>
  );
}

type Source = Exclude<MessageOrigin, "user" | "agent" | "other">;
const SOURCE_ICON: Record<Source, LucideIcon> = { workflow: WorkflowIcon, automation: CalendarClockIcon, plugin: PuzzleIcon, system: InfoIcon };

/** O nome de quem pediu, com o que a tarefa diz dele. */
function useSourceTitle(origin: Source, read: ReadMessage, task: Task | undefined | null, opening: boolean): [name: string, detail: string] {
  const { t } = useTranslation();
  const plugins = usePlugins(origin === "plugin").data;
  const meta = task?.meta ?? {};
  switch (origin) {
    case "workflow":
      return [t(meta["workflow-run.review"] != null ? "transcript.opening.review" : "transcript.opening.step"), [meta[WORKFLOW_NAME_META], meta["workflow-run.step"]].filter(Boolean).join(" · ")];
    case "automation": return [(opening && (meta["schedule.name"] ?? meta["bot.name"])) || t("origin.one.automation"), messageSummary(read)];
    case "plugin": return [plugins?.find((plugin) => plugin.id === read.plugin)?.manifest?.name ?? read.plugin ?? t("origin.one.plugin"), messageSummary(read)];
    case "system": return [t("origin.one.system"), messageSummary(read)];
  }
}

export function FromSource({ message, read, origin, taskId, opening }: Props & { origin: Source }) {
  const task = useTask(taskId ?? "").data;
  const [name, detail] = useSourceTitle(origin, read, task, opening);
  const Icon = SOURCE_ICON[origin];
  const body: ReactNode = origin === "workflow"
    ? <StepText text={read.text} run={task?.meta?.[WORKFLOW_RUN_META]} />
    : <p className="wrap-anywhere whitespace-pre-wrap">{read.text}</p>;
  return (
    <div className="group flex flex-col gap-1">
      <Attachments message={message} taskId={taskId} />
      <Disclosure className="border-line rounded-lg border text-sm" triggerClassName="text-muted-fg hover:text-fg px-3 py-2 text-xs font-normal" summary={<>
          <Icon aria-hidden className="size-3.5 shrink-0" />
          <span className="min-w-0 truncate"><span className="text-fg/80 font-medium">{name}</span>{detail && ` · ${detail}`}</span>
        </>}>
        <div className="border-line flex flex-col gap-2 border-t px-3 py-2"><Question answer={read.answer} />{body}</div>
      </Disclosure>
      <PartCards cards={read.cards} className="max-w-full items-start" />
      <Foot message={message} text={read.text} />
    </div>
  );
}
