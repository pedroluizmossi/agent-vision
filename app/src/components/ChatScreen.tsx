import { useScope, useWorkspaces, workspaceMembers } from "@/lib/workspaces";
// O chat como tela principal: começar uma conversa (`#/chat`) e continuar uma (`#/chat/<id>`). É o mesmo chat do
// painel inferior, com a largura toda; o painel continua servindo às conversas laterais.
import { useRef } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  ArrowUpRightIcon,
  BugIcon,
  CalendarClockIcon,
  CircleAlertIcon,
  CompassIcon,
  FlaskConicalIcon,
  GitCompareArrowsIcon,
  InboxIcon,
  NetworkIcon,
  MessageSquareIcon,
  SparklesIcon,
} from "lucide-react";
import { useChatDraft } from "@/hooks/use-chat-draft";
import { useNow } from "@/hooks/use-now";
import { api, type Project, type Task } from "@/api";
import { isAssistantConversation } from "@/lib/assistant";
import { useChats, useProjects } from "@/lib/daemon";
import { relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import { PluginChat } from "./PluginSurfaces";
import { NewChatForm, type Folder } from "./NewChatForm";
import { StatusDot } from "./StatusBadge";
import { SystemHealth } from "./SystemHealth";
import { AgentFace, TaskMark } from "./TaskFace";
import { PlainButton } from "@/components/PlainButton";

const SUGGESTIONS = [
  { key: "architecture", icon: CompassIcon },
  { key: "changes", icon: GitCompareArrowsIcon },
  { key: "bug", icon: BugIcon },
  { key: "tests", icon: FlaskConicalIcon },
] as const;

/** Sem projeto quem responde é o assistente: o assunto é o agent-vision, e não o código de uma pasta. */
const ASSISTANT_SUGGESTIONS = [
  { key: "waiting", icon: InboxIcon },
  { key: "failed", icon: CircleAlertIcon },
  { key: "schedule", icon: CalendarClockIcon },
  { key: "plan", icon: NetworkIcon },
] as const;

const RECENT_LIMIT = 4;

/** `workspaceId`: a conversa no espaço (ADR 0056), nas pastas dos projetos dele e com o mapa que o daemon monta. */
export function NewChatScreen({ projectId, workspaceId, coordinate }: { projectId?: string; workspaceId?: string; coordinate?: boolean }) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  // Um rascunho só, com a pasta em que ele começou: o Chat do cabeçalho muda o projeto em foco conforme a tela de origem.
  const scope = workspaceId ? `chat:${workspaceId}` : "chat";
  // O texto é gravado e sobrevive ao app; o resto do rascunho (`scope`) fica em memória.
  const draft = useChatDraft(workspaceId ? `workspace:${workspaceId}` : "chat");
  const { setPrompt } = draft;
  const containerRef = useRef<HTMLDivElement>(null);
  /** O texto que uma sugestão pôs no campo vazio. */
  const suggested = useRef("");
  const chats = useChats(true, useScope().param).data ?? [];
  const projectQuery = useProjects();
  const projects = projectQuery.data ?? [];
  const spaces = useWorkspaces();

  const space = workspaceId ? spaces.data?.find((w) => w.id === workspaceId) : undefined;
  const spaceFolders: Folder[] = space
    ? workspaceMembers(space, projects, i18n.resolvedLanguage).map((p) => ({ key: p.id, label: p.name, path: p.path }))
    : [];
  const focusedProject = projectId ? projects.find((p) => p.id === projectId) : undefined;
  const projectChats = space
    ? chats.filter((c) => c.meta?.["workspace.id"] === space.id)
    : focusedProject ? chats.filter((c) => projectOf(c.origin_dir ?? c.cwd, projects)?.id === focusedProject.id) : [];
  /** As da pasta escolhida ou, com o assistente, as dele; sem nenhuma, as últimas de qualquer lugar. */
  const recentChats = (assistant: boolean): Task[] => {
    const own = assistant ? chats.filter(isAssistantConversation) : projectChats;
    return (own.length > 0 || space ? own : chats).slice(0, RECENT_LIMIT);
  };

  if (workspaceId && (spaces.isPending || projectQuery.isPending)) return null;
  if (workspaceId && (!space || projectQuery.isError || spaces.isError)) {
    return <p role="alert" className="text-failed text-center text-sm">{spaces.error?.message ?? projectQuery.error?.message ?? t("ws.chatMissing")}</p>;
  }

  // Uma sugestão não apaga o que já foi escrito: entra depois do texto. Só outra sugestão ocupa o lugar dela.
  const pickSuggestion = (text: string) => {
    const keep = draft.prompt.trim() !== "" && draft.prompt !== suggested.current;
    const next = keep ? `${draft.prompt}\n\n${text}` : text;
    suggested.current = keep ? "" : text;
    setPrompt(next);
    requestAnimationFrame(() => {
      const textarea = containerRef.current?.querySelector("textarea");
      if (!textarea) return;
      textarea.focus();
      textarea.setSelectionRange(next.length, next.length);
    });
  };

  return (
    <section
      aria-label={t("chat.screen")}
      className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto overscroll-y-contain"
      style={{
        backgroundImage:
          "radial-gradient(ellipse 65% 42% at 50% 0%, color-mix(in oklch, var(--ui-primary) 7%, transparent), transparent 72%)",
      }}
    >
      <div
        ref={containerRef}
        className="mx-auto my-auto flex w-full max-w-3xl flex-col gap-7 px-4 py-8 md:px-8 md:py-12"
      >
        <div className="flex flex-col gap-4">
          {space && spaceFolders.length === 0 && <p role="alert" className="text-failed text-center text-sm">{t("ws.chatEmpty")}</p>}
          <NewChatForm
            scope={scope}
            projectId={projectId}
            {...(space
              ? { own: { folders: spaceFolders, send: ({ attachments = [], ...input }) => api.openWorkspaceChat(space.id, { ...input, attachments }) } }
              : {
                coordinate,
                onCoordinate: (active: boolean) => void navigate({ to: "/chat", search: s => ({ ...s, coordinate: active || undefined }), replace: true }),
              })}
            prominent
            className="max-w-none p-0"
            input={draft}
            heading={({ agent, agentOk, assistant }) => <>
              <header className="mb-3 flex flex-col items-center gap-2.5 text-center">
                {coordinate ? <NetworkIcon aria-hidden className="size-10 text-primary" /> : assistant ? (
                  <span className="bg-primary/15 text-primary rounded-pill mb-0.5 flex size-10 items-center justify-center">
                    <SparklesIcon aria-hidden className="size-5" />
                  </span>
                ) : agentOk && (
                  <div className="mb-0.5 flex items-center justify-center">
                    <AgentFace
                      agent={agent}
                      size="lg"
                      fallback={
                        <span className="border-line bg-muted/60 text-primary flex size-10 items-center justify-center rounded-xl border">
                          <MessageSquareIcon aria-hidden className="size-5" />
                        </span>
                      }
                    />
                  </div>
                )}
                <h1 className="text-2xl font-semibold tracking-tight sm:text-3xl">
                  {space ? t("ws.chatTitle", { name: space.name }) : t(coordinate ? "orch.goal" : assistant ? "assistant.new.title" : "chat.newTitle")}
                </h1>
                <p className="text-muted-fg max-w-lg text-sm">
                  {t(space ? "ws.chatHint" : coordinate ? "orch.goalHint" : assistant ? "assistant.new.hint" : "chat.newHint")}
                </p>
                {space && spaceFolders.length > 1 && <p className="text-muted-fg max-w-lg text-xs">{t("ws.chatWarn")}</p>}
              </header>
              {assistant && <SystemHealth onAsk={agentOk ? pickSuggestion : undefined} />}
            </>}
            onStarted={(task) => void navigate({ to: "/chat/$taskId", params: { taskId: task.id }, search: (s) => s })}
            footer={({ assistant, project }) => <>
              {!coordinate && <Suggestions assistant={assistant} onPick={pickSuggestion} />}
              <div className="flex flex-wrap items-center justify-center gap-2 empty:hidden">
                <PluginChat key={project?.id} project={project?.id}
                  insert={(text) => setPrompt((old) => [old, text].filter(Boolean).join("\n\n"))} />
              </div>
              <RecentChats chats={recentChats(assistant)} projects={projects} />
            </>}
          />
        </div>
      </div>
    </section>
  );
}

function Suggestions({ assistant, onPick }: { assistant: boolean; onPick: (text: string) => void }) {
  const { t } = useTranslation();
  const [prefix, items] = assistant ? ["assistant.suggest", ASSISTANT_SUGGESTIONS] as const : ["chat.suggest", SUGGESTIONS] as const;
  return (
    <div aria-label={t("chat.suggestions")} className="flex flex-wrap items-center justify-center gap-2">
      {items.map(({ key, icon: Icon }) => (
        <PlainButton
          key={key}
          onClick={() => onPick(t(`${prefix}.${key}Prompt`))}
          className="border-line bg-bg/60 text-muted-fg hover:border-muted-fg/40 hover:bg-muted hover:text-fg focus-visible:outline-primary inline-flex cursor-pointer items-center gap-1.5 rounded-pill border px-3 py-1.5 text-xs transition-colors focus-visible:outline-2"
        >
          <Icon aria-hidden className="size-3.5 shrink-0" />
          <span>{t(`${prefix}.${key}`)}</span>
        </PlainButton>
      ))}
    </div>
  );
}

function RecentChats({ chats, projects }: { chats: Task[]; projects: Project[] }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  if (chats.length === 0) return null;
  return (
    <section aria-label={t("chat.recent")} className="mt-3 flex flex-col gap-2.5">
      <h2 className="text-muted-fg px-0.5 text-xs font-medium tracking-wide uppercase">
        {t("chat.recent")}
      </h2>
      <ul className="grid gap-2 sm:grid-cols-2">
        {chats.map((chat) => {
          const project = projectOf(chat.origin_dir ?? chat.cwd, projects);
          const when = relative(chat.finished_at ?? chat.started_at ?? chat.created_at, now);
          return (
            <li key={chat.id} className="min-w-0">
              <Link
                to="/chat/$taskId"
                params={{ taskId: chat.id }}
                search={(s) => s}
                className="border-line hover:border-muted-fg/40 hover:bg-muted/60 group flex items-start gap-2.5 rounded-xl border px-3.5 py-2.5 no-underline transition-colors"
              >
                <TaskMark task={chat} size="sm" status={chat.status} className="mt-0.5 shrink-0" />
                <div className="min-w-0 flex-1">
                  <p className="text-fg truncate text-sm font-medium">{taskName(chat)}</p>
                  <p className="text-muted-fg mt-1 flex items-center gap-1.5 text-xs">
                    <StatusDot status={chat.status} />
                    {project && <span className="truncate">{project.name}</span>}
                    {project && <span aria-hidden>·</span>}
                    <span className="shrink-0 tabular-nums">{when}</span>
                  </p>
                </div>
                <ArrowUpRightIcon
                  aria-hidden
                  className="text-muted-fg mt-0.5 size-3.5 shrink-0 opacity-0 transition-opacity group-hover:opacity-100"
                />
              </Link>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
