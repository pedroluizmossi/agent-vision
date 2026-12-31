import { WorkspaceSource } from "./WorkspacePicker";
import { SessionMenu } from "@/components/menus/SessionMenu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { ListTreeIcon, MessagesSquareIcon, PauseIcon, PlayIcon, PlusIcon, SquareKanbanIcon } from "lucide-react";
import { activeCount, isSettled, type Task } from "@/api";
import { useActiveChats, useBoardCounts, useChatSubtasks, useProjectChats, useProjectGit, useProjects, useTasks, useUsage } from "@/lib/daemon";
import { useRepoStatus } from "@/lib/repo-status";
import { sessionKey, useProjectSessions, useSessionStatsMap } from "@/lib/sessions";
import { SessionCost } from "@/components/SessionStats";
import { activeInProject, projectOf } from "@/lib/projects";
import { runAction } from "@/lib/actions";
import { count, money, relative, shortId } from "@/lib/format";
import { rowCost, useCostDisplay } from "@/lib/cost";
import { taskTitle } from "@/lib/task-actions";
import { conversationRoute, isUserChat } from "@/lib/chats";
import { useUserSettings } from "@/lib/settings-context";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { ActionButton } from "./ActionButton";
import { StopAllButton } from "./StopAllButton";
import { ProjectInstructions } from "./ProjectInstructions";
import { ProjectTools } from "./ProjectTools";
import { ProjectDefaultsForm } from "./ProjectDefaultsForm";
import { ProjectServices } from "./ProjectServices";
import { ProjectTerminalDelegation } from "./ProjectTerminalDelegation";
import { ProjectDeliveries } from "./ProjectDeliveries";
import { ProjectCommits } from "./ProjectCommits";
import { ProjectCode } from "./ProjectCode";
import { ProjectIcon } from "./ProjectIcon";
import { RepoStatusSummary } from "./RepoStatusSummary";
import { FileBrowserButton } from "./FileBrowserButton";
import { LocalGitSummary } from "./LocalGitSummary";
import { ProjectBots } from "./bots/ProjectBots";

const NONE: Task[] = [];

/**
 * Tudo de um projeto num lugar: git, tarefas abertas, custo do mês, sessões. Os arquivos e o histórico
 * completo do git são dos plugins da Loja; um arquivo aberto aparece no editor do centro (`CenterEditorSplit`).
 */
export function ProjectView({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const registered = useProjects();
  const projects = registered.data ?? [];
  const project = projects.find((p) => p.id === projectId);
  const { countChats } = useUserSettings();
  const git = useProjectGit(project?.id).data;
  const repoStatus = useRepoStatus().data?.find(({ project }) => project.id === projectId);
  const counts = useBoardCounts({ project: projectId, period: "all", chats: countChats }, !!project).data;
  const taskList = useTasks();
  const loaded = taskList.data ?? NONE;
  const chats = useProjectChats(projectId).data ?? NONE;
  const delegated = useChatSubtasks().data ?? NONE;
  const activeChats = useActiveChats().data;
  const tasks = useMemo(
    () => countChats ? [...loaded, ...chats.filter(isUserChat), ...delegated].sort((a, b) => b.created_at.localeCompare(a.created_at)) : loaded,
    [countChats, loaded, chats, delegated],
  );
  const usage = useUsage(30).data;
  const sessionList = useProjectSessions();
  const sessions = sessionList.data?.sessions ?? [];
  const sessionStats = useSessionStatsMap().data;
  const now = Date.now();
  const costMode = useCostDisplay();

  const mine = useMemo(
    () => tasks.filter((task) => projectOf(task.origin_dir ?? task.cwd, projects)?.id === projectId),
    [tasks, projects, projectId],
  );
  const active = mine.filter((task) => !isSettled(task.status));
  const recent = mine.filter((task) => isSettled(task.status) && !task.parent_id).slice(0, 8);
  const monthCost = usage?.filter((row) => projectOf(row.cwd, projects)?.id === projectId).reduce((sum, row) => sum + rowCost(row, costMode), 0);
  const projectSessions = sessions.filter((s) => s.cwd && projectOf(s.cwd, projects)?.id === projectId).slice(0, 6);

  if (registered.isPending) return <p role="status" className="av-shimmer text-muted-fg p-8 text-sm">{t("projectView.loading")}</p>;
  if (registered.isLoadingError) return <p role="alert" className="text-failed p-8 text-sm">{registered.error.message}</p>;
  if (!project) return <p className="text-muted-fg p-8 text-sm">{t("projectView.notFound")}</p>;
  return (
    <section className="flex min-h-0 flex-col gap-6 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <ProjectIcon name={project.name} className="size-5" /> {project.name}
          </h1>
          <p className="text-muted-fg truncate font-mono text-xs">{project.path}</p>
          {project.paused && <p role="status" className="text-queued mt-1 text-sm">{t("pause.banner")}</p>}
          {/* Sem remoto conhecido, o resumo do git vem só da pasta. */}
          {(repoStatus || git) && <div className="mt-2">{repoStatus ? <RepoStatusSummary repo={repoStatus} /> : <LocalGitSummary project={project} git={git} large />}</div>}
        </div>
        <div className="flex flex-wrap gap-2">
          <FileBrowserButton>{t("taskFiles.title")}</FileBrowserButton>
          <ActionButton id="project.pause" target={{ kind: "project", project, cwd: project.path }} pressed={!!project.paused} hint={t("pause.hint")}>
            {project.paused ? <PlayIcon aria-hidden /> : <PauseIcon aria-hidden />} {t(project.paused ? "pause.resume" : "pause.pause")}
          </ActionButton>
          <StopAllButton project={{ id: projectId, name: project.name }} active={activeInProject(projectId, projects, loaded, activeChats)} />
          <ActionButton id="project.openEditor" target={{ kind: "project", project, cwd: project.path }} hint={t("editor.hint")} />
          <ActionButton id="project.exportTasks" target={{ kind: "project", project, cwd: project.path }} />
          <Button render={<Link to="/board/$projectId" params={{ projectId }} search={(s) => ({ ...s, view: "plan" })} />}>
            <ListTreeIcon aria-hidden /> {t("plannedWork.title")}
          </Button>
          <Button render={<Link to="/board/$projectId" params={{ projectId }} />}>
            <SquareKanbanIcon aria-hidden /> {t("projectView.board")}
          </Button>
          <Button render={<Link to="/projects/$projectId/conversation" params={{ projectId }} search={(s) => s} />}>
            <MessagesSquareIcon aria-hidden /> {t("projectConversation.open")}
          </Button>
          <Button className="bg-primary text-primary-fg border-primary" onClick={() => runAction("tasks.delegate", { kind: "prefill", prompt: "", cwd: project.path })}>
            <PlusIcon aria-hidden /> {t("projectView.delegate")}
          </Button>
        </div>
      </header>

      <dl className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Stat label={t("projectView.active")} value={counts && count(activeCount(counts))} />
        <Stat label={t("projectView.review")} value={counts && count(counts.review)} />
        <Stat label={t("projectView.failed")} value={counts && count(counts.failed)} />
        <Stat label={t("projectView.cost30")} value={monthCost === undefined ? undefined : money(monthCost)} />
      </dl>

      <ProjectCode project={project} />

      <ProjectTerminalDelegation project={project} />
      <ProjectServices project={project} />

      <ProjectDeliveries project={project} />

      <div id="project-settings"><ProjectInstructions project={project} /></div>
      <ProjectTools project={project} />

      <WorkspaceSource project={project} />
      <ProjectDefaultsForm project={project} />

      <ProjectCommits projectId={projectId} />

      <div className="grid gap-6 lg:grid-cols-2">
        <ProjectBots project={project} />
        <TaskList title={t("projectView.activeTasks")} empty={t(taskList.isPending ? "projectView.loadingList" : "projectView.noActive")} tasks={active} now={now} />
        <TaskList title={t("projectView.recentTasks")} empty={t(taskList.isPending ? "projectView.loadingList" : "projectView.noRecent")} tasks={recent} now={now} />
        <section aria-labelledby="pv-sessions" className="flex flex-col gap-2">
          <h2 id="pv-sessions" className="text-sm font-medium">{t("projectView.sessions")}</h2>
          {projectSessions.length === 0 ? <p className="text-muted-fg text-sm">{t(sessionList.isPending ? "projectView.loadingList" : "projectView.noSessions")}</p> : (
            <ul className="flex flex-col gap-1 text-sm">
              {projectSessions.map((s) => (
                <li key={`${s.agent}:${s.id}`} className="flex items-center gap-2">
                  <AgentChip agent={s.agent} />
                  <SessionMenu session={s}><Link to="/sessions/$agent/$sessionId" params={{ agent: s.agent, sessionId: s.id }} className="min-w-0 flex-1 truncate">
                    {s.title || t("session.untitled")}
                  </Link></SessionMenu>
                  <SessionCost stats={sessionStats?.get(sessionKey(s.agent, s.id))} className="text-xs" />
                  <span className="text-muted-fg text-xs">{relative(new Date(s.updated_at_ms).toISOString(), now)}</span>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </section>
  );
}

/** Sem `value`, o número ainda não chegou: um zero diria que não há nada. */
function Stat({ label, value = "—" }: { label: string; value?: string }) {
  return (
    <div className="border-line rounded-lg border px-4 py-3">
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd data-av-figure className="text-lg font-semibold tabular-nums">{value}</dd>
    </div>
  );
}

function TaskList({ title, empty, tasks, now }: { title: string; empty: string; tasks: Task[]; now: number }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">{title}</h2>
      {tasks.length === 0 ? <p className="text-muted-fg text-sm">{empty}</p> : (
        <ul className="flex flex-col gap-1 text-sm">
          {tasks.map((task) => (
            <li key={task.id} className="flex items-center gap-2">
              <StatusBadge status={task.status} />
              <TaskMenu task={task}><Link to={conversationRoute(task)} params={{ taskId: task.id }} className="min-w-0 flex-1 truncate">{taskTitle(task)}</Link></TaskMenu>
              <span className="text-muted-fg font-mono text-xs">{shortId(task.id)}</span>
              <span className="text-muted-fg text-xs">{relative(task.created_at, now)}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
