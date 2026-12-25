import { useScope, useWorkspaces, workspaceMembers } from "@/lib/workspaces";
// O chat como tela principal: começar uma conversa (`#/chat`) e continuar uma (`#/chat/<id>`). É o mesmo chat do
// painel inferior, com a largura toda; o painel continua servindo às conversas laterais.
import { useRef } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  ArrowUpRightIcon,
  BugIcon,
  CompassIcon,
  FlaskConicalIcon,
  GitCompareArrowsIcon,
  NetworkIcon,
  MessageSquareIcon,
} from "lucide-react";
import { useChatDraft } from "@/hooks/use-chat-draft";
import { useNow } from "@/hooks/use-now";
import { api } from "@/api";
import { useChats, useProjects, useTask } from "@/lib/daemon";
import { relative } from "@/lib/format";
import { useChatDetailsOpen } from "@/lib/layout";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import { ChatDetails } from "./ChatDetails";
import { PluginChat } from "./PluginSurfaces";
import { ChatView } from "./ChatView";
import type { SubagentRoute } from "./SubagentScope";
import { NewChatForm, type Folder } from "./NewChatForm";
import { StatusDot } from "./StatusBadge";
import { AgentFace, TaskMark } from "./TaskFace";

const SUGGESTIONS = [
  { key: "architecture", icon: CompassIcon },
  { key: "changes", icon: GitCompareArrowsIcon },
  { key: "bug", icon: BugIcon },
  { key: "tests", icon: FlaskConicalIcon },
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
  const chats = useChats(true, useScope().param).data ?? [];
  const projectQuery = useProjects();
  const projects = projectQuery.data ?? [];
  const spaces = useWorkspaces();
  const now = useNow(60_000);

  const space = workspaceId ? spaces.data?.find((w) => w.id === workspaceId) : undefined;
  const spaceFolders: Folder[] = space
    ? workspaceMembers(space, projects, i18n.resolvedLanguage).map((p) => ({ key: p.id, label: p.name, path: p.path }))
    : [];
  const focusedProject = projectId ? projects.find((p) => p.id === projectId) : undefined;
  const projectChats = space
    ? chats.filter((c) => c.meta?.["workspace.id"] === space.id)
    : focusedProject ? chats.filter((c) => projectOf(c.origin_dir ?? c.cwd, projects)?.id === focusedProject.id) : [];
  const recentChats = (projectChats.length > 0 || space ? projectChats : chats).slice(0, RECENT_LIMIT);

  if (workspaceId && (spaces.isPending || projectQuery.isPending)) return null;
  if (workspaceId && (!space || projectQuery.isError || spaces.isError)) {
    return <p role="alert" className="text-failed text-center text-sm">{spaces.error?.message ?? projectQuery.error?.message ?? t("ws.chatMissing")}</p>;
  }

  const pickSuggestion = (text: string) => {
    setPrompt(text);
    requestAnimationFrame(() => {
      const textarea = containerRef.current?.querySelector("textarea");
      if (!textarea) return;
      textarea.focus();
      textarea.setSelectionRange(text.length, text.length);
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
            heading={({ agent, agentOk, project }) => (
              <header className="mb-3 flex flex-col items-center gap-2.5 text-center">
                <PluginChat key={project?.id} project={project?.id}
                  insert={(text) => setPrompt((old) => [old, text].filter(Boolean).join("\n\n"))} />
                {coordinate ? <NetworkIcon aria-hidden className="size-10 text-primary" /> : agentOk && (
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
                  {space ? t("ws.chatTitle", { name: space.name }) : t(coordinate ? "orch.goal" : "chat.newTitle")}
                </h1>
                <p className="text-muted-fg max-w-lg text-sm">{t(space ? "ws.chatHint" : coordinate ? "orch.goalHint" : "chat.newHint")}</p>
                {space && spaceFolders.length > 1 && <p className="text-muted-fg max-w-lg text-xs">{t("ws.chatWarn")}</p>}
              </header>
            )}
            onStarted={(task) => void navigate({ to: "/chat/$taskId", params: { taskId: task.id }, search: (s) => s })}
          />

          {!coordinate && <div aria-label={t("chat.suggestions")} className="flex flex-wrap items-center justify-center gap-2">
            {SUGGESTIONS.map(({ key, icon: Icon }) => (
              <button
                key={key}
                type="button"
                onClick={() => pickSuggestion(t(`chat.suggest.${key}Prompt`))}
                className="border-line bg-bg/60 text-muted-fg hover:border-muted-fg/40 hover:bg-muted hover:text-fg focus-visible:outline-primary inline-flex cursor-pointer items-center gap-1.5 rounded-pill border px-3 py-1.5 text-xs transition-colors focus-visible:outline-2"
              >
                <Icon aria-hidden className="size-3.5 shrink-0" />
                <span>{t(`chat.suggest.${key}`)}</span>
              </button>
            ))}
          </div>}
        </div>

        {recentChats.length > 0 && (
          <section aria-label={t("chat.recent")} className="flex flex-col gap-2.5">
            <h2 className="text-muted-fg px-0.5 text-xs font-medium tracking-wide uppercase">
              {t("chat.recent")}
            </h2>
            <ul className="grid gap-2 sm:grid-cols-2">
              {recentChats.map((chat) => {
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
        )}
      </div>
    </section>
  );
}

export function ChatScreen({ taskId, subagent }: { taskId: string; subagent?: SubagentRoute }) {
  const { t } = useTranslation();
  const task = useTask(taskId);
  const [open, setOpen] = useChatDetailsOpen();
  if (task.isPending) return null;
  if (!task.data) return <p role="status" className="text-muted-fg p-8 text-center text-sm">{t("panel.chatGone")}</p>;
  return (
    <section aria-label={t("chat.screen")} className="flex min-h-0 min-w-0 flex-1 flex-col">
      <ChatView
        task={task.data}
        subagent={subagent}
        details={{
          open,
          toggle: () => setOpen(!open),
          render: (messages, events) => <ChatDetails task={task.data!} messages={messages} events={events} onClose={() => setOpen(false)} />,
        }}
      />
    </section>
  );
}
