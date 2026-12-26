/**
 * O rosto de quem trabalha numa tarefa (`lib/agent-faces.ts`): o do bot que a abriu, senão o do preset, senão o da
 * CLI. Nos bots e presets, a identificação da CLI segue a preferência de Aparência. Decorativo: o nome vem escrito ao lado.
 *
 *   <TaskFace task={task} size="sm" />      // tarefa: bot, preset ou CLI
 *   <AgentFace agent="codex" size="xs" />   // só a CLI (seletores, assistente de configuração)
 *   <TaskFaceLine task={task} />            // rosto e nome, no começo de cada resposta da conversa
 *
 * - Some com a preferência **Rostos dos agents** desligada: quem usa mantém o nome ou o `AgentChip` ao lado.
 * - `status` (só `TaskFace`): com **Estado no rosto** ligado, um anel na cor do estado, que pulsa enquanto roda
 *   (para com a preferência de movimento).
 */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { MessageSquareIcon } from "lucide-react";
import { AGENT_SHORT_LABEL, AGENT_LABEL, type AgentKind, type Task, type TaskStatus } from "@/api";
import { CLI_FACE, cliFace, taskFace, type Face } from "@/lib/agent-faces";
import { taskOrigin } from "@/lib/bot-origin";
import { isUserChat } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useBots, usePresets } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { AgentChip } from "./StatusBadge";
import { BotMark } from "./bots/BotOrigin";
import { EntityAvatar, type AvatarSize } from "./EntityAvatar";

const RING: Record<TaskStatus, string> = {
  queued: "ring-queued",
  running: "ring-running",
  waiting: "ring-waiting",
  blocked: "ring-blocked",
  review: "ring-review",
  completed: "ring-completed",
  failed: "ring-failed",
  cancelled: "ring-cancelled",
};

const CLI_BADGE: Record<AvatarSize, string> = {
  xs: "size-3!",
  sm: "size-3.5!",
  md: "size-4!",
  lg: "size-5!",
  xl: "size-7!",
};

type FaceTask = Pick<Task, "agent" | "preset_id" | "meta">;

/** O rosto da tarefa, ou `null` com a preferência desligada. */
function useTaskFace(task: FaceTask): Face | null {
  const settings = useUserSettings();
  const presets = usePresets().data;
  const bots = useBots(settings.agentFaces && !!task.meta?.["bot.id"]).data;
  return settings.agentFaces ? taskFace(task, presets, bots, settings.cliFaces) : null;
}

export function TaskFace({ task, size = "sm", status, className, metadata, showName }: {
  metadata?: boolean;
  showName?: boolean;
  task: FaceTask;
  size?: AvatarSize;
  /** O estado para o anel (com a preferência ligada). */
  status?: TaskStatus;
  className?: string;
}) {
  const ring = useUserSettings().faceStatusRing;
  const face = useTaskFace(task);
  if (!face) return null;
  return (
    <>
      <Shown face={face} agent={task.agent} size={size} status={ring ? status : undefined} className={className} />
      {showName && face.kind !== "cli" && <span className="ms-1 max-w-36 truncate text-sm font-medium">{face.name}</span>}
      {!metadata && face.kind !== "cli" && <CliIcon agent={task.agent} />}
    </>
  );
}

function CliIcon({ agent, overlay, decorative }: { agent: AgentKind; overlay?: AvatarSize; decorative?: boolean }) {
  const mode = useUserSettings().cliIdentity;
  if (mode !== (overlay ? "overlay" : "beside")) return null;
  return (
    <span title={AGENT_LABEL[agent]} className={cx("inline-flex shrink-0 self-center", overlay && "absolute -right-0.5 -bottom-0.5")}>
      {!overlay && !decorative && <span className="sr-only">{AGENT_LABEL[agent]}</span>}
      <EntityAvatar avatar={CLI_FACE[agent]} name={AGENT_LABEL[agent]} size="xs"
        className={overlay ? CLI_BADGE[overlay] : "size-3.5!"} />
    </span>
  );
}

/** Nas linhas que já têm metadados, a identificação ocupa o lugar do selo da CLI. */
export function TaskCli({ task, variant = "chip" }: {
  task: FaceTask;
  variant?: "chip" | "plain" | "short" | "icon";
}) {
  const face = useTaskFace(task);
  const mode = useUserSettings().cliIdentity;
  if (variant === "icon") return face && face.kind !== "cli" ? <CliIcon agent={task.agent} /> : null;
  const label = (variant === "short" ? AGENT_SHORT_LABEL : AGENT_LABEL)[task.agent];
  if (face && (face.kind === "cli" || mode !== "beside")) return <span className="sr-only">{label}</span>;
  const icon = face ? <CliIcon agent={task.agent} decorative /> : undefined;
  if (variant !== "chip") return <span className="inline-flex shrink-0 items-center gap-1">{icon}{label}</span>;
  return <AgentChip agent={task.agent} icon={icon} />;
}

/** Rosto e nome de quem responde, numa linha discreta acima da resposta. */
export function TaskFaceLine({ task, status }: { task: FaceTask; status?: TaskStatus }) {
  const ring = useUserSettings().faceStatusRing;
  const face = useTaskFace(task);
  if (!face) return null;
  return (
    <div className="text-muted-fg mb-2 flex min-w-0 items-center gap-1.5 text-xs">
      <Shown face={face} agent={task.agent} size="xs" status={ring ? status : undefined} />
      <span className="min-w-0 truncate font-medium">{face.name}</span>
      {face.kind !== "cli" && <CliIcon agent={task.agent} />}
    </div>
  );
}

/**
 * A marca de uma tarefa em linhas densas (lateral, tabela, quadro, mural): com os rostos ligados, o rosto dela (o do bot
 * leva a origem no `title`, como o `BotMark`); a tarefa agendada ainda mostra o relógio ao lado. Desligados, o `BotMark`.
 */
export function TaskMark({ task, className, status, size = "xs", metadata, showName }: {
  metadata?: boolean;
  showName?: boolean;
  task: Pick<Task, "agent" | "preset_id" | "meta">;
  className?: string;
  status?: TaskStatus;
  size?: AvatarSize;
}) {
  const faces = useUserSettings().agentFaces;
  if (!faces) return <BotMark task={task} className={className} />;
  const face = <TaskFace task={task} size={size} status={status} metadata={metadata} showName={showName} />;
  if (taskOrigin(task)?.botId) return <BotMark task={task} className={className} face={face} />;
  return (
    <span className={cx("inline-flex shrink-0 items-center gap-1", className)}>
      {face}
      <BotMark task={task} />
    </span>
  );
}

/** O que separa a conversa da tarefa nas listas que juntam as duas (quadro, tabela, Atividade). */
export function ChatMark({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!isUserChat(task)) return null;
  return (
    <span title={t("chat.mark")} className="text-muted-fg shrink-0">
      <MessageSquareIcon aria-hidden className="size-3.5" />
      <span className="sr-only">{t("chat.mark")}: </span>
    </span>
  );
}

/** O rosto de uma subtarefa da árvore, para as linhas de entrega da conversa; fora da árvore, nada. */
export function subtaskFace(tree: readonly Task[] | undefined, id: string) {
  const child = tree?.find((task) => task.id === id);
  return child ? <TaskFace task={child} size="xs" className="ring-bg rounded-sm ring-1" /> : null;
}

export function AgentFace({ agent, size = "sm", className, fallback = null }: {
  agent: AgentKind;
  size?: AvatarSize;
  className?: string;
  /** O que mostrar com os rostos desligados (a `BrandDot`, por exemplo). */
  fallback?: ReactNode;
}) {
  const settings = useUserSettings();
  if (!settings.agentFaces) return fallback;
  return <Shown face={cliFace(agent, settings.cliFaces)} agent={agent} size={size} className={className} />;
}

function Shown({ face, agent, size, status, className }: {
  face: Face;
  agent: AgentKind;
  size: AvatarSize;
  status?: TaskStatus;
  className?: string;
}) {
  return (
    <span aria-hidden title={face.name} data-face={face.kind} className={cx("relative inline-flex shrink-0", className)}>
      <EntityAvatar
        avatar={face.avatar}
        name={face.name}
        size={size}
        className={cx(
          status && "ring-offset-bg ring-2 ring-offset-1",
          status && RING[status],
          status === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      />
      {face.kind !== "cli" && <CliIcon agent={agent} overlay={size} />}
    </span>
  );
}
