import { useProjectWorkspace } from "@/lib/task-workspace";
import { PauseProjectButton } from "./PauseProjectButton";
import { StopAllButton } from "./StopAllButton";
import { ExportTasksButton } from "./ExportTasksButton";
import { SessionMenu } from "@/components/menus/SessionMenu";
import { DesktopBadge } from "./DesktopBadge";
import { ToolWindowMenu } from "@/components/workbench/ToolWindowMenu";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useRouterState, useSearch } from "@tanstack/react-router";
import type { TFunction } from "i18next";
import { Trans, useTranslation } from "react-i18next";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronRightIcon, CornerDownRightIcon, EllipsisIcon, FolderPlusIcon, HandIcon, HourglassIcon, MessageSquareIcon, PinIcon, RotateCwIcon, TagIcon } from "lucide-react";
import { LocalGitSummary } from "./LocalGitSummary";
import { SidebarBacklogTree, useSidebarBacklog } from "./SidebarBacklog";
import { AGENT_LABEL, AGENT_SHORT_LABEL, activeCount, isSettled, type ActiveSession, type AgentKind, type Project, type SessionStats, type Task, type TaskCounts, type TaskStatus } from "@/api";
import type { ActiveChild } from "@/bindings/core";
import { useNow } from "@/hooks/use-now";
import { useAddProject, useLabels, useModels, useProjectChats, useProjectGit, useProjects, useRemoveProject, useTaskCounts, useTasks } from "@/lib/daemon";
import { usePanel } from "@/lib/bottom-panel";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { taskHeading, taskName } from "@/lib/task-name";
import { setGroupOpen, setSectionCollapsed, setSessionAgent, setSubtasksOpen, setTaskLabel, setTaskPinnedOnly, useSidebarState } from "@/lib/sidebar-state";
import { aggregateStatus, childProgress, nestSubtasks, type ChildProgress } from "@/lib/task-tree";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { useOpenInEditor } from "./OpenInEditor";

import { TaskMenu } from "./menus/TaskMenu";
import { terminalsQuery, useOpenTerminal } from "@/lib/terminals";
import type { ActivityIndicator, SessionActivity } from "@/lib/user-settings";
import { basename, count, elapsed } from "@/lib/format";
import { trimPath } from "@/lib/paths";
import { projectOf } from "@/lib/projects";
import { sessionKey, useActiveSessions, useProjectSessions, useSessionStatsMap, type LocalSession } from "@/lib/sessions";
import { SessionCost } from "@/components/SessionStats";
import { backgroundCount, countPhases, liveSessions, modelLabel, recentSessions, sessionCard, sessionSubagents, sortSessions, type LivePhase } from "@/lib/sidebar-sessions";
import { useUserSettings } from "@/lib/settings-context";
import { isRunning, useJobs } from "@/lib/jobs";
import { Ago, TaskDuration } from "./LiveTime";
import { SidebarRow } from "./SidebarRow";
import { JobItem } from "./JobItem";
import { FILTERS, type Filter } from "@/router-search";
import { AddProjectDialog } from "./AddProjectDialog";
import { ProjectIcon } from "./ProjectIcon";
import { AgentChip, BrandDot, StatusDot } from "./StatusBadge";
import { TaskCli, TaskMark } from "./TaskFace";
import { LabelList } from "./TaskLabels";
import { defineControl } from "@/lib/control-actions";

const refreshSessionsAction = defineControl("projectSidebar.refreshSessions", "sidebar.refreshSessions");
const loadTasksAction = defineControl("projectSidebar.loadTasks", "contextMenu.actions");
const showMoreAction = defineControl("projectSidebar.showMore", "sidebar.showMore");
const showLessAction = defineControl("projectSidebar.showLess", "sidebar.showLess");
const openChatAction = defineControl("projectSidebar.openChat", "contextMenu.actions");
const boardAction = defineControl("projectSidebar.board", "projectView.board");
const titleAction = defineControl("projectSidebar.title", "plannedWork.title");
const taskFilesTitleAction = defineControl("projectSidebar.taskFilesTitle", "taskFiles.title");
const projectSettingsAction = defineControl("projectSidebar.projectSettings", "contextMenu.projectSettings");
const buttonAction = defineControl("projectSidebar.button", "stopAll.button");


/** Filtros da lateral guardados em `av.sidebar`, somados ao filtro de estado da URL. */
export type TaskListFilter = { pinnedOnly?: boolean; label?: string | null };

/** O que espera uma ação do usuário, nas tarefas principais. */
const YOUR_TURN: ReadonlySet<TaskStatus> = new Set(["review", "blocked", "failed"]);

const FILTER_TEST: Record<Filter, (task: Task) => boolean> = {
  active: (t) => !isSettled(t.status),
  yours: (t) => !t.parent_id && YOUR_TURN.has(t.status),
  all: () => true,
  failed: (t) => t.status === "failed",
};

export function applyFilter(tasks: Task[], filter: Filter, { pinnedOnly, label }: TaskListFilter = {}): Task[] {
  return tasks.filter((t) =>
    FILTER_TEST[filter](t) &&
    (!pinnedOnly || !!t.pinned) &&
    (!label || !!t.labels?.includes(label)),
  );
}

export function isFiltered(filter: Filter, { pinnedOnly, label }: TaskListFilter = {}): boolean {
  return filter !== "all" || !!pinnedOnly || !!label;
}

export function filterCount(counts: TaskCounts | undefined, filter: Filter, roots = false): number | undefined {
  if (!counts) return undefined;
  // Só as contagens das principais servem: com as subtarefas junto, não há como separar.
  if (filter === "yours") return roots ? counts.review + counts.blocked + counts.failed : undefined;
  if (filter === "active") return activeCount(counts);
  if (filter === "failed") return counts.failed;
  return Object.values(counts).reduce((sum, n) => sum + n, 0);
}

type Group = {
  key: string;
  project?: Project;
  cwd: string;
  tasks: Task[];
  sessions: LocalSession[];
  activeTasks: number;
  activeSessions: number;
};

/** A session counts as active with an open terminal or when its history changed recently. */
export const RECENT_SESSION_MS = 5 * 60_000;

function groups(
  projects: Project[],
  tasks: Task[],
  filter: Filter,
  extra: TaskListFilter,
  sessions: LocalSession[],
  isSessionActive: (session: LocalSession) => boolean,
  locale: string | undefined,
): Group[] {
  const group = (key: string, cwd: string, project?: Project): Group =>
    ({ key, project, cwd, tasks: [], sessions: [], activeTasks: 0, activeSessions: 0 });
  const registered = new Map<string, Group>(
    projects.map((p) => [p.id, group(p.id, p.path, p)]),
  );
  const outside = new Map<string, Group>();
  const shown = new Set(applyFilter(tasks, filter, extra));
  for (const task of tasks) {
    const project = projectOf(task.cwd, projects);
    let target = project && registered.get(project.id);
    if (!target) {
      const cwd = trimPath(task.cwd);
      target = outside.get(cwd);
      if (!target) outside.set(cwd, (target = group(`cwd:${cwd}`, cwd)));
    }
    if (shown.has(task)) target.tasks.push(task);
    if (!isSettled(task.status)) target.activeTasks++;
  }
  for (const session of sessions) {
    const project = projectOf(session.cwd, projects);
    const target = project && registered.get(project.id);
    if (!target) continue;
    target.sessions.push(session);
    if (isSessionActive(session)) target.activeSessions++;
  }
  const byName = (a: Group, b: Group) =>
    (a.project?.name ?? basename(a.cwd)).localeCompare(b.project?.name ?? basename(b.cwd), locale);
  const visibleOutside = [...outside.values()].filter((g) => g.tasks.length > 0);
  return [...[...registered.values()].sort(byName), ...visibleOutside.sort(byName)];
}

const SESSION_FILTERS = ["all", "claude_code", "codex", "omp", "agy"] as const;
// Etiquetas nunca têm espaço (`normalizeLabel`), então este valor não colide com nenhuma.
const ALL_LABELS = "all labels";

export function ProjectSidebar({
  pluginLinks,
  disabled,
  indicator = "count",
  sessionActivity = "recent",
}: {
  pluginLinks?: React.ReactNode;
  disabled?: boolean;
  indicator?: ActivityIndicator;
  sessionActivity?: SessionActivity;
}) {
  const { t, i18n } = useTranslation();
  const tasks = useTasks();
  const counts = useTaskCounts();
  const projects = useProjects();
  const filter = useSearch({ from: "__root__" }).filter ?? "all";
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const sessions = useProjectSessions();
  const agent = useSidebarState((s) => s.agent);
  const pinnedOnly = useSidebarState((s) => s.pinnedOnly);
  const label = useSidebarState((s) => s.label);
  const extra = useMemo(() => ({ pinnedOnly, label }), [pinnedOnly, label]);
  const labelsInUse = useLabels().data ?? [];
  // A etiqueta escolhida continua na lista mesmo depois de sair de uso, para dar para voltar a "Todas".
  const labelOptions = label && !labelsInUse.some((l) => l.label === label)
    ? [label, ...labelsInUse.map((l) => l.label)]
    : labelsInUse.map((l) => l.label);
  const settings = useUserSettings();
  // As sessões das tarefas do av já aparecem como tarefas; só entram na lista se pedir.
  const local = (sessions.data?.sessions ?? []).filter(
    (s) => (agent === "all" || s.agent === agent) && (settings.showTaskSessions || !s.task_id),
  );
  // Sem as contagens do daemon, conta o que já veio, com o mesmo critério do topo.
  const countable = settings.countSubtasks ? (tasks.data ?? []) : (tasks.data ?? []).filter((t) => !t.parent_id);
  const terminals = useQuery(terminalsQuery);
  const now = useNow(30_000);
  const live = new Set(
    (terminals.data ?? []).filter((term) => term.exit_code == null && term.session_id).map((term) => `${term.agent}:${term.session_id}`),
  );
  // Uma consulta só, a mesma do mural ao vivo; no modo compacto, nenhuma.
  const { sessionDetails } = settings;
  const activeSessions = useActiveSessions(Number(settings.liveSessionMinutes), {
    enabled: sessionDetails !== "compact" && (projects.data ?? []).length > 0,
    staleTime: 30_000,
  }).data;
  const liveByKey = useMemo(
    () => liveSessions(sessionDetails === "compact" ? undefined : activeSessions),
    [sessionDetails, activeSessions],
  );
  const isSessionActive = (s: LocalSession) =>
    live.has(`${s.agent}:${s.id}`) ||
    (sessionActivity === "recent" && !s.archived && now - s.updated_at_ms < RECENT_SESSION_MS);
  const list = groups(projects.data ?? [], tasks.data ?? [], filter, extra, local, isSessionActive, i18n.resolvedLanguage);
  const selected = list.find((group) =>
    group.tasks.some((task) => task.id === params.taskId) ||
    group.sessions.some((session) => session.id === params.sessionId && session.agent === params.agent),
  );
  const noProjects = projects.isSuccess && projects.data.length === 0;

  return (
    <aside aria-label={t("sidebar.projects")} className="flex min-h-0 min-w-0 flex-col">
      {pluginLinks}
      <div className="space-y-2 border-b border-line p-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{t("sidebar.projects")}</h2>
          <div className="flex items-center gap-1">
            {!noProjects && (
              <Button
                aria-label={t("sidebar.refreshSessions")}
                title={t("sidebar.refreshSessions")}
                {...refreshSessionsAction.button(() => sessions.refetch(), { disabled: sessions.isFetching })}
                className="size-7 p-0"
              >
                <RotateCwIcon aria-hidden className="size-3.5" />
              </Button>
            )}
            <AddProjectDialog disabled={disabled} />
            <ToolWindowMenu id="projects" />
          </div>
        </div>
        <p className="text-muted-fg text-xs">{t("sidebar.tasks")}</p>
        <SegmentedControl
          aria-label={t("sidebar.filterTasks")}
          value={filter}
          onValueChange={(value) =>
            value && navigate({ to: ".", search: (s) => ({ ...s, filter: value as Filter }) })
          }
          className="h-auto w-full flex-wrap"
        >
          <SegmentedControlIndicator />
          {FILTERS.map((f) => (
            <SegmentedControlItem key={f} value={f} className="flex-auto gap-1 px-1 text-xs">
              {t(`sidebar.taskFilter.${f}`)}
              <span aria-hidden className="text-muted-fg tabular-nums">
                {/* As contagens do daemon não conhecem fixadas e etiquetas: com eles, conta o que já veio. */}
                {(pinnedOnly || label ? undefined : filterCount(counts.data, f, !settings.countSubtasks))
                  ?? (f === "yours" ? null : applyFilter(countable, f, extra).length)}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <div className="flex items-center gap-2">
          <Toggle
            pressed={pinnedOnly}
            onPressedChange={setTaskPinnedOnly}
            title={t("sidebar.pinnedOnly")}
            className="shrink-0 gap-1.5 text-xs"
          >
            <PinIcon aria-hidden className="size-3.5" />
            {t("sidebar.pinnedOnly")}
          </Toggle>
          {labelOptions.length > 0 && (
            <Select
              value={label ?? ALL_LABELS}
              onValueChange={(value) => setTaskLabel(typeof value === "string" && value !== ALL_LABELS ? value : null)}
              items={[{ value: ALL_LABELS, label: t("sidebar.allLabels") }, ...labelOptions.map((l) => ({ value: l, label: l }))]}
            >
              <SelectTrigger aria-label={t("sidebar.labelFilter")} title={t("sidebar.labelFilter")} className="min-w-0 flex-1 justify-between text-xs">
                <TagIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                <SelectValue className="min-w-0 truncate" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_LABELS}>{t("sidebar.allLabels")}</SelectItem>
                {labelOptions.map((l) => (
                  <SelectItem key={l} value={l}>{l}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </div>
        {!noProjects && (
          <>
            <p className="text-muted-fg text-xs">{t("sidebar.sessions")}</p>
            {/* Nomes completos só quando cabem; numa barra estreita, os curtos. */}
            <div className="@container w-full">
              <SegmentedControl
                aria-label={t("sidebar.filterSessions")}
                value={agent}
                onValueChange={(value) => value && setSessionAgent(value)}
                className="w-full"
              >
                <SegmentedControlIndicator />
                {SESSION_FILTERS.map((value) => (
                  <SegmentedControlItem
                    key={value}
                    value={value}
                    title={value === "all" ? undefined : AGENT_LABEL[value]}
                    aria-label={value === "all" ? undefined : AGENT_LABEL[value]}
                    className="min-w-0 flex-1 px-1"
                  >
                    {value === "all" ? t("sidebar.allSessions") : (
                      <span className="inline-flex min-w-0 items-center gap-1.5">
                        <BrandDot brand={AGENT_BRAND[value]} className="size-1.5" />
                        <span className="truncate @sm:hidden">{AGENT_SHORT_LABEL[value]}</span>
                        <span className="hidden truncate @sm:inline">{AGENT_LABEL[value]}</span>
                      </span>
                    )}
                  </SegmentedControlItem>
                ))}
              </SegmentedControl>
            </div>
          </>
        )}
      </div>

      <div className="relative min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-y-contain p-2">
        {noProjects && (
          <div className="text-muted-fg flex flex-col items-center gap-2 p-4 text-center text-sm">
            <FolderPlusIcon aria-hidden className="size-6" />
            <p>{t("sidebar.noProjects")}</p>
          </div>
        )}
        {sessions.isLoading && <p role="status" className="av-shimmer text-muted-fg p-2 text-xs">{t("sidebar.loadingSessions")}</p>}
        {sessions.isError && <p role="alert" className="text-failed p-2 text-xs">{t("sidebar.sessionsError")}</p>}
        {!!sessions.data?.unreadable && (
          <p role="status" className="text-muted-fg p-2 text-xs">{t("sidebar.unreadableSessions", { count: sessions.data.unreadable })}</p>
        )}
        {list.length === 0 && !noProjects && !sessions.isLoading && (
          <p className="text-muted-fg p-4 text-center text-sm">{t("sidebar.noMatchingProjects")}</p>
        )}
        {settings.sidebarJobs && <SidebarJobs />}
        {list.map((group) => (
          <ProjectGroup
            key={group.key}
            group={group}
            filtered={isFiltered(filter, extra)}
            indicator={indicator}
            live={liveByKey}
            initiallyOpen={group === (selected ?? list[0])}
            selection={group === selected ? (params.taskId ?? `${params.agent}:${params.sessionId}`) : undefined}
          />
        ))}
        {tasks.hasNextPage && (
          <Button
            {...loadTasksAction.button(() => void tasks.fetchNextPage(), { disabled: tasks.isFetchingNextPage })}
            className="w-full text-xs"
          >
            {t(tasks.isFetchingNextPage ? "sidebar.loadingOlderTasks" : "sidebar.loadOlderTasks")}
          </Button>
        )}
      </div>
    </aside>
  );
}

function ProjectGroup({
  group,
  filtered,
  indicator,
  live,
  initiallyOpen,
  selection,
}: {
  group: Group;
  filtered: boolean;
  indicator: ActivityIndicator;
  /** Sessões ativas por `agent:id`. */
  live: ReadonlyMap<string, ActiveSession>;
  initiallyOpen: boolean;
  /** Item selecionado dentro deste projeto; ao mudar, o projeto se expande para mostrá-lo. */
  selection?: string;
}) {
  const { t } = useTranslation();
  const { project, cwd } = group;
  const name = project?.name ?? basename(cwd);
  const saved = useSidebarState((s) => s.open[group.key]);
  const open = saved ?? initiallyOpen;
  const setOpen = (next: boolean) => setGroupOpen(group.key, next);
  useEffect(() => {
    if (selection) setGroupOpen(group.key, true);
  }, [selection, group.key]);
  const [stop, setStop] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const addProject = useAddProject();
  const navigate = useNavigate();

  const editor = useOpenInEditor({ project: project?.id ?? "" });
  const terminal = useOpenTerminal();
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="border-line rounded-lg border">
      {project && stop && <StopProject project={project} dismiss={() => setStop(false)} />}
      <ActionMenu extra={project && <ProjectActions project={project} stop={() => setStop(true)} />} className="group/header flex items-center gap-1 pr-1" target={{
        kind: "project", project, cwd, editor, adding: addProject.isPending,
        open: () => project && void navigate({ to: "/projects/$projectId", params: { projectId: project.id } }),
        conversation: () => project && void navigate({ to: "/projects/$projectId/conversation", params: { projectId: project.id } }),
        copy: (text) => void copyText(text, "sidebar.pathCopied"),
        add: () => addProject.mutate(cwd, { onError: (e) => toast.error(t("projects.addError"), { description: e.message }) }),
        remove: () => setConfirmRemove(true),
        opening: terminal.isPending,
        terminal: () => terminal.mutate({ agent: null, cwd, session_id: null }, {
          onError: (e) => toast.error(t("terminal.openError"), { description: e.message }),
        }),
      }}>
        <CollapsibleTrigger aria-label={t("sidebar.project", { name })} title={cwd} className="group min-w-0 flex-1 gap-2 px-2 py-2 text-left">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <ProjectIcon name={name} dim={!project} className="size-4" />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{name}</span>
            {project ? <GitSummary project={project} live={open} /> : (
              <span className="text-muted-fg block truncate text-xs">{t("sidebar.outsideProjects", { path: cwd })}</span>
            )}
          </span>
          <Activity group={group} indicator={indicator} />
        </CollapsibleTrigger>
        <MenuTrigger
          aria-label={t("sidebar.projectOptions", { name })}
          title={t("sidebar.projectOptionsHint")}
          className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 opacity-0 shadow-none group-hover/header:opacity-100 focus-visible:opacity-100 data-open:opacity-100"
        >
          <EllipsisIcon aria-hidden className="size-3.5" />
        </MenuTrigger>
      </ActionMenu>
      {project && <RemoveProjectDialog project={project} open={confirmRemove} onOpenChange={setConfirmRemove} />}
      {/* O padding fica dentro: na caixa animada, ele seria o piso da altura e o cartão daria um pulo no fim. */}
      <CollapsiblePanel>
        <div className="space-y-2 px-2 pb-2">
          <GroupItems group={group} live={live} filtered={filtered} label={project ? name : cwd} />
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

export function GitSummary({ project, live = true }: { project: Project; live?: boolean }) {
  const git = useProjectGit(project.id, live).data;
  return <LocalGitSummary project={project} git={git} />;
}

function Activity({ group, indicator }: { group: Group; indicator: ActivityIndicator }) {
  const { t, i18n } = useTranslation();
  const { activeTasks, activeSessions } = group;
  if (activeTasks === 0 && activeSessions === 0) return null;
  const items = [
    activeTasks > 0 && { key: "tasks", count: activeTasks, label: t("sidebar.activeTasks", { count: activeTasks }), dot: "bg-running", badge: "bg-running/15 text-running" },
    activeSessions > 0 && { key: "sessions", count: activeSessions, label: t("sidebar.activeSessions", { count: activeSessions }), dot: "bg-primary", badge: "bg-primary/15 text-primary" },
  ].filter((item) => !!item);
  const label = items.map((item) => item.label).join(" · ");

  return (
    <span data-activity={indicator} title={label} className="flex shrink-0 items-center gap-1">
      <span className="sr-only">{label}</span>
      {items.map((item) =>
        indicator === "dot" ? (
          <span
            key={item.key}
            aria-hidden
            className={cx("size-2 rounded-pill", item.dot, item.key === "tasks" && "animate-pulse motion-reduce:animate-none")}
          />
        ) : (
          <span key={item.key} aria-hidden className={cx("min-w-5 rounded-pill px-1.5 text-center text-xs font-medium tabular-nums", item.badge)}>
            {item.count.toLocaleString(i18n.resolvedLanguage)}
          </span>
        ),
      )}
    </span>
  );
}

function RemoveProjectDialog({ project, open, onOpenChange }: { project: Project; open: boolean; onOpenChange: (open: boolean) => void }) {
  const { t } = useTranslation();
  const removeProject = useRemoveProject();
  return (
    <AlertDialog open={open} onOpenChange={(next, details) => {
      onOpenChange(next);
      if (!next && details.returnValue === "confirm") {
        removeProject.mutateAsync(project.id).catch((e: Error) =>
          toast.error(t("sidebar.removeError"), { description: e.message }),
        );
      }
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("sidebar.removeConfirmTitle", { name: project.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          <Trans t={t} i18nKey="sidebar.removeConfirmDescription" components={{ path: <code className="font-mono">{project.path}</code> }} />
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">{t("sidebar.removeProject")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export const SIDEBAR_PAGE = 10;

/**
 * Shows the first items of a long list, growing on demand, and always keeps the selected item and the
 * first `least` items visible.
 */
function useLimited<T>(items: T[], selectedIndex: number, least = 0) {
  const [limit, setLimit] = useState(SIDEBAR_PAGE);
  const shown = Math.min(items.length, Math.max(limit, selectedIndex + 1, least));
  return {
    visible: items.slice(0, shown),
    remaining: items.length - shown,
    more: () => setLimit(shown + SIDEBAR_PAGE * 2),
    less: shown > Math.max(SIDEBAR_PAGE, least) ? () => setLimit(SIDEBAR_PAGE) : undefined,
  };
}

/** Os jobs rodando, acima dos projetos (Configurações → Barra lateral). Some quando nada roda. */
function SidebarJobs() {
  const { t } = useTranslation();
  const jobs = (useJobs().data ?? []).filter(isRunning);
  if (jobs.length === 0) return null;
  return (
    <section aria-label={t("sidebar.jobs")}>
      <Section title={t("sidebar.jobs")} stateKey="jobs" reveal={false}>
        <ul className="border-line rounded-lg border">
          {jobs.map((job) => <JobItem key={job.id} job={job} className="px-2" />)}
        </ul>
      </Section>
    </section>
  );
}

function Section({ title, stateKey, reveal, children }: { title: string; stateKey: string; reveal: boolean; children: ReactNode }) {
  const collapsed = useSidebarState((s) => !!s.collapsed[stateKey]);
  useEffect(() => {
    if (reveal) setSectionCollapsed(stateKey, false);
  }, [reveal, stateKey]);
  return (
    <Collapsible open={!collapsed} onOpenChange={(open) => setSectionCollapsed(stateKey, !open)}>
      <CollapsibleTrigger className="group text-muted-fg hover:text-fg flex w-full items-center gap-1 px-1 pt-1 text-left text-xs font-medium">
        <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
        <span className="min-w-0 flex-1 truncate">{title}</span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="space-y-2 pt-2">{children}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ShowMore({ remaining, more, less }: { remaining: number; more: () => void; less?: () => void }) {
  const { t } = useTranslation();
  if (remaining <= 0 && !less) return null;
  return (
    <div className="flex gap-2">
      {remaining > 0 && (
        <Button {...showMoreAction.button(more)} className="flex-1 text-xs">
          {t("sidebar.showMore", { count: remaining })}
        </Button>
      )}
      {less && (
        <Button {...showLessAction.button(less)} className="flex-1 text-xs">
          {t("sidebar.showLess")}
        </Button>
      )}
    </div>
  );
}

function GroupItems({ group, live, filtered, label }: { group: Group; live: ReadonlyMap<string, ActiveSession>; filtered: boolean; label: string }) {
  const { project } = group;
  return (
    <>
      {project && <ChatItems project={project} label={label} stateKey={`${group.key}:chats`} />}
      <TaskItems tasks={group.tasks} filtered={filtered} label={label} stateKey={`${group.key}:tasks`} />
      {project && <BacklogItems project={project} label={label} stateKey={`${group.key}:backlog`} />}
      {project && <SessionItems sessions={group.sessions} live={live} label={label} stateKey={`${group.key}:sessions`} />}
    </>
  );
}

/**
 * As conversas avulsas (os chats do usuário) abertas na pasta do projeto, filtradas pelo daemon. Ficam fora do quadro
 * e da lista de tarefas; clicar abre a conversa na tela de chat. Some sem conversas.
 */
const EMPTY_TASKS: Task[] = [];

function ChatItems({ project, label, stateKey }: { project: Project; label: string; stateKey: string }) {
  const { t } = useTranslation();
  const mine = useProjectChats(project.id).data ?? EMPTY_TASKS;
  const { tabs, active, open } = usePanel();
  const navigate = useNavigate();
  const routeChat = useRouterState({ select: (s) => /^\/chat\/([^/]+)/.exec(s.location.pathname)?.[1] });
  const page = useLimited(mine, -1);
  if (mine.length === 0) return null;
  const current = open ? tabs.find((tab) => tab.id === active) : undefined;
  const shown = routeChat ?? (current?.kind === "chat" ? current.taskId : undefined);
  return (
    <Section title={t("sidebar.chatCount", { count: mine.length })} stateKey={stateKey} reveal={false}>
      <ul aria-label={t("sidebar.projectChats", { name: label })} className="flex flex-col gap-1">
        {page.visible.map((chat) => (
          <li key={chat.id}>
            <TaskMenu task={chat}><Button
              {...openChatAction.button(() => void navigate({ to: "/chat/$taskId", params: { taskId: chat.id }, search: (s) => s }))}
              aria-current={chat.id === shown ? "true" : undefined}
              title={chat.prompt}
              className="aria-current:border-primary h-auto w-full justify-start rounded-lg px-2.5 py-1.5 text-left font-normal"
            >
              <SidebarRow
                mark={<TaskMark task={chat} metadata />}
                title={taskName(chat)}
                meta={<>
                  <StatusDot status={chat.status} title={t(`task.status.${chat.status}`)} />
                  <span className="sr-only">{t(`task.status.${chat.status}`)}: </span>
                  <TaskCli task={chat} variant="short" />{" "}
                  <span className="ml-auto shrink-0 tabular-nums">
                    {isSettled(chat.status) ? <Ago iso={chat.created_at} /> : <TaskDuration task={chat} />}
                  </span>
                </>}
              />
            </Button></TaskMenu>
          </li>
        ))}
      </ul>
      <ShowMore {...page} />
    </Section>
  );
}

/** Épicos, features e tarefas planejadas do projeto; some sem planejamento ou com a opção desligada. */
function BacklogItems({ project, label, stateKey }: { project: Project; label: string; stateKey: string }) {
  const { t } = useTranslation();
  const enabled = useUserSettings().sidebarBacklog;
  const { nodes, open } = useSidebarBacklog(project.id);
  if (!enabled || nodes.length === 0) return null;
  return (
    <Section title={t("sidebar.backlogCount", { count: open })} stateKey={stateKey} reveal={false}>
      <SidebarBacklogTree projectId={project.id} nodes={nodes} label={label} />
      <Link
        to="/board/$projectId"
        params={{ projectId: project.id }}
        search={(s) => ({ ...s, view: "plan", item: undefined })}
        className="text-primary block px-1 text-xs underline-offset-2 hover:underline"
      >
        {t("sidebar.openBacklog")}
      </Link>
    </Section>
  );
}

/** Valor da linha que abre e fecha as subtarefas de uma tarefa no `Listbox`. */
const SUBTASKS_PREFIX = "subtasks:";

function TaskItems({ tasks, filtered, label, stateKey }: { tasks: Task[]; filtered: boolean; label: string; stateKey: string }) {
  const { t: translate } = useTranslation();
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const flip = useFlip<HTMLDivElement>({ enter: false });
  const expanded = useSidebarState((s) => s.subtasks);
  // De todas as carregadas, não só das filtradas: em Ativas, as filhas que acabaram saem da lista e contam.
  const loaded = useTasks().data;
  const progress = useMemo(() => childProgress(loaded ?? []), [loaded]);
  // Fixadas primeiro; dentro de cada grupo, a ordem do daemon (mais novas antes). As subtarefas
  // ficam dentro da tarefa principal da árvore delas.
  const nested = useMemo(
    () => nestSubtasks([...tasks].sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned))),
    [tasks],
  );
  const selected = nested.findIndex((n) => n.task.id === params.taskId || n.subtasks.some((s) => s.id === params.taskId));
  const selectedParent = selected >= 0 && nested[selected]!.task.id !== params.taskId ? nested[selected]!.task.id : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(selectedParent, true);
  }, [selectedParent]);
  const page = useLimited(nested, selected);

  return (
    <Section title={translate("sidebar.taskCount", { count: nested.length })} stateKey={stateKey} reveal={selected >= 0}>
        {tasks.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate(filtered ? "sidebar.noMatchingTasks" : "sidebar.noTasks")}</p> : (
          <Listbox
            ref={flip}
            aria-label={translate("sidebar.projectTasks", { name: label })}
            className="task-list"
            value={params.taskId ?? null}
            onValueChange={(id) => {
              if (typeof id !== "string") return;
              if (id.startsWith(SUBTASKS_PREFIX)) {
                const parent = id.slice(SUBTASKS_PREFIX.length);
                setSubtasksOpen(parent, !expanded[parent]);
              } else navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s });
            }}
          >
            {page.visible.flatMap(({ task, subtasks }) => {
              const open = !!expanded[task.id];
              const items = [<TaskOption key={task.id} task={task} progress={progress.get(task.id)} />];
              if (subtasks.length > 0) {
                items.push(<SubtasksToggle key={`${SUBTASKS_PREFIX}${task.id}`} parent={task} subtasks={subtasks} open={open} />);
                if (open) items.push(...subtasks.map((sub) => <TaskOption key={sub.id} task={sub} progress={progress.get(sub.id)} nested />));
              }
              return items;
            })}
          </Listbox>
        )}
        <ShowMore {...page} />
    </Section>
  );
}

/** A linha "↳ N" de uma tarefa com subtarefas: estado agregado e quantas são; abre e fecha a lista. */
function SubtasksToggle({ parent, subtasks, open }: { parent: Task; subtasks: Task[]; open: boolean }) {
  const { t } = useTranslation();
  const status = aggregateStatus(subtasks) ?? "completed";
  const state = t(`task.status.${status}`);
  return (
    <NestedToggle
      value={`${SUBTASKS_PREFIX}${parent.id}`}
      name={t(open ? "sidebar.hideSubtasks" : "sidebar.showSubtasks", { count: subtasks.length, status: state })}
      total={subtasks.length}
      text={t("sidebar.subtaskCount", { count: subtasks.length })}
      open={open}
      mark={<StatusDot status={status} title={state} />}
    />
  );
}

/** A linha "↳ N" que abre e fecha o que está aninhado: subtarefas de uma tarefa, subagents de uma sessão. */
function NestedToggle({ value, name, total, text, open, mark }: {
  value: string;
  name: string;
  total: number;
  text: string;
  open: boolean;
  mark?: ReactNode;
}) {
  return (
    <ListboxItem
      value={value}
      label={name}
      aria-label={name}
      data-open={open ? "" : undefined}
      data-subtasks-toggle=""
      data-flip-id={value}
      className="text-muted-fg data-highlighted:bg-muted hover:text-fg -mt-1 ms-4 flex items-center gap-1.5 rounded-lg px-2 py-0.5 text-left text-xs"
    >
      <ChevronRightIcon aria-hidden className={cx("size-3 shrink-0", open && "rotate-90")} />
      <CornerDownRightIcon aria-hidden className="size-3 shrink-0" />
      <span aria-hidden className="tabular-nums">{count(total)}</span>
      {mark}
      <span aria-hidden className="truncate">{text}</span>
    </ListboxItem>
  );
}

function TaskOption({ task: t, progress, nested = false }: { task: Task; progress?: ChildProgress; nested?: boolean }) {
  const { t: translate } = useTranslation();
  return (
    <TaskMenu task={t}>
      <ListboxItem
        value={t.id}
        label={taskName(t)}
        data-flip-id={t.id}
        className={cx(
          // Sem largura fixa: a lista é uma coluna que estica os itens, e a margem da subtarefa
          // encolhe o cartão em vez de empurrá-lo para fora (w-full + ms-4 passava da borda).
          "av-enter group flex min-w-0 flex-col gap-1 self-stretch rounded-lg border border-line px-2.5 py-2 text-left",
          "data-highlighted:bg-muted data-selected:border-primary data-selected:ring-1 data-selected:ring-primary",
          nested && "ms-4",
        )}
      >
        <SidebarRow
          mark={<TaskMark task={t} metadata />}
          title={<>
            {t.pinned && (
              <>
                <PinIcon aria-hidden className="text-primary me-1 inline size-3 align-[-1px]" />
                <span className="sr-only">{translate("sidebar.pinned")} </span>
              </>
            )}
            {taskHeading(t)}
          </>}
          extra={<>
            <LabelList labels={t.labels} />{" "}
            {t.status === "failed" && t.failure && (
              <span className="text-failed ps-4 text-xs">{translate(`failure.${t.failure}.title`)} </span>
            )}
            {t.status === "blocked" && <span className="text-blocked ps-4 text-xs">{translate("task.status.blocked")} </span>}
            {t.status === "waiting" && <WaitingProgress progress={progress} />}{" "}
          </>}
          meta={<>
          <StatusDot status={t.status} title={translate(`task.status.${t.status}`)} />
          <span className="sr-only">{translate(`task.status.${t.status}`)}: </span>
          <TaskCli task={t} variant="plain" />{" "}
          {t.role && <span className="min-w-0 truncate capitalize">{t.role}</span>}{" "}
          {/* Aninhada, a subtarefa já está sob a linha "↳ N subtarefas"; o selo só vale solta (filtros). */}
          {t.parent_id && !nested && (
            <span className="inline-flex shrink-0 items-center gap-1">
              <CornerDownRightIcon aria-hidden className="size-3" />
              {translate("sidebar.subtask")}
            </span>
          )}{" "}
          {t.turns > 1 && <span className="shrink-0 tabular-nums">{translate("sidebar.turnCount", { count: t.turns })}</span>}{" "}
          <span className="ml-auto shrink-0 tabular-nums">
            {isSettled(t.status) ? <Ago iso={t.created_at} /> : <TaskDuration task={t} />}
          </span>
          </>}
        />
      </ListboxItem>
    </TaskMenu>
  );
}

/** "Aguardando subtarefas · 3/10", a barra e quantas rodam e esperam na fila. */
function WaitingProgress({ progress }: { progress?: ChildProgress }) {
  const { t } = useTranslation();
  const label = t("task.status.waiting");
  if (!progress) return <span className="text-waiting ps-4 text-xs">{label} </span>;
  const { total, settled, running, queued } = progress;
  const detail = [
    running > 0 && t("task.tree.count.running", { count: running }),
    queued > 0 && t("task.tree.count.queued", { count: queued }),
  ].filter(Boolean).join(" · ");
  return (
    <span className="flex min-w-0 flex-col gap-1 ps-4 text-xs">
      <span className="text-waiting tabular-nums">{label} {t("task.childProgress", { done: settled, total })} </span>
      <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
        <span className="av-bar bg-waiting block h-full rounded-pill" style={{ width: `${(settled / total) * 100}%` }} />
      </span>
      {detail && <span className="text-muted-fg tabular-nums">{detail} </span>}
    </span>
  );
}

/**
 * Selo de uma sessão que pertence a uma tarefa do av; leva à tarefa. Fica dentro da opção da
 * sessão, então não deixa o clique escolher a sessão também.
 */
function TaskSessionBadge({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  return (
    <Link
      to="/tasks/$taskId"
      params={{ taskId }}
      search={(s) => s}
      title={t("sidebar.openSessionTask")}
      aria-label={t("sidebar.openSessionTask")}
      onClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => e.stopPropagation()}
      className="border-line text-muted-fg hover:text-fg hover:border-input rounded-pill border px-1.5 no-underline"
    >
      {t("sidebar.taskBadge")}
    </Link>
  );
}

/** Estado de uma sessão viva: bolinha que pulsa rodando, ampulheta em segundo plano, mão levantada aguardando. O texto vai junto. */
function SessionPhaseMark({ phase, background }: { phase: LivePhase; background: number }) {
  const { t } = useTranslation();
  const label = phase === "background"
    ? t("sidebar.sessionPhase.background", { count: background })
    : t(`sidebar.sessionPhase.${phase}`);
  return (
    <span data-phase={phase} title={label} className="inline-flex h-5 w-3.5 shrink-0 items-center justify-center">
      {phase === "running"
        ? <span aria-hidden className="bg-running size-2 animate-pulse rounded-pill motion-reduce:animate-none" />
        : phase === "background"
        ? <HourglassIcon aria-hidden className="text-running size-3.5" />
        : <HandIcon aria-hidden className="text-primary size-3.5" />}
      <span className="sr-only">{label}: </span>
    </span>
  );
}

/** O chip do agent com o nome curto, para sobrar espaço para o modelo na mesma linha. */
function ShortAgentChip({ agent }: { agent: AgentKind }) {
  return (
    <span
      data-brand={AGENT_BRAND[agent]}
      title={AGENT_LABEL[agent]}
      className="text-brand border-brand/40 bg-brand/10 shrink-0 rounded-pill border px-1.5 py-px font-medium"
    >
      {AGENT_SHORT_LABEL[agent]}
    </span>
  );
}

type ModelNames = (agent: AgentKind, id: string) => string;

/**
 * Rótulos dos modelos (`Opus 5.5`, `GPT-6.2-Sol`). Uma consulta por agent, só dos pedidos; o catálogo do
 * Claude Code é por alias e não diz o nome dos ids gravados nas sessões, então nem é consultado.
 */
function useModelNames(agents: ReadonlySet<AgentKind>): ModelNames {
  const codex = useModels("codex", agents.has("codex")).data;
  const omp = useModels("omp", agents.has("omp")).data;
  const agy = useModels("agy", agents.has("agy")).data;
  const catalog = { codex, omp, agy } as const;
  return (agent, id) => modelLabel(id, agent === "claude_code" ? undefined : catalog[agent]);
}

function SessionCardBody({ session, live, stats, models }: {
  session: LocalSession;
  live: ActiveSession | undefined;
  stats: SessionStats | undefined;
  models: ModelNames;
}) {
  const { t } = useTranslation();
  const { sessionDetails } = useUserSettings();
  const card = sessionCard(sessionDetails, live, stats);
  const model = card.model ?? (sessionDetails === "full" ? session.desktop?.model : null);
  const modelName = model && models(session.agent, model);
  const date = new Date(session.updated_at_ms).toISOString();
  const tip = card.stats && sessionTip(card.stats, t);
  // A dica repete o modelo e as mensagens, que podem não caber na linha.
  const title = [modelName, card.messages != null && t("sidebar.sessionMessages", { count: card.messages }), tip].filter(Boolean).join(" · ");
  const detailed = model != null || card.messages != null;
  // Parada, a linha de dados é uma só; o que tem estado ou selo pode quebrar, como sempre.
  const oneLine = detailed && !session.desktop && !card.phase && !session.archived && !session.task_id;
  return (
    <span title={title || undefined} className="flex min-w-0 flex-col">
      <SidebarRow
        mark={card.phase && <SessionPhaseMark phase={card.phase} background={backgroundCount(live)} />}
        title={session.title || t("sidebar.untitledSession")}
        metaClassName={cx("gap-x-2 gap-y-1", oneLine ? "whitespace-nowrap" : "flex-wrap")}
        after={<>
          {card.action && <span className="text-muted-fg truncate text-xs" title={card.action}>{card.action}</span>}
          {tip && <span className="sr-only"> {tip}</span>}
        </>}
        meta={<>
        {session.desktop ? <DesktopBadge desktop={session.desktop} /> : detailed ? <ShortAgentChip agent={session.agent} /> : <AgentChip agent={session.agent} />}{" "}
        {session.archived && <span>{t("sidebar.archivedSession")}</span>}
        {session.task_id && <TaskSessionBadge taskId={session.task_id} />}
        {/* Numa linha só, o que não cabe quebra para a linha de baixo da caixa, que é cortada: some inteiro, na
            ordem inversa da prioridade, e o horário (fora da caixa) nunca. O primeiro item, vazio, deixa até o
            item seguinte quebrar. */}
        <span className={oneLine ? "-ms-2 flex h-[1lh] min-w-0 flex-1 flex-wrap content-start gap-x-2 overflow-hidden" : "contents"}>
          {oneLine && <span aria-hidden className="h-[1lh] w-0" />}
          <SessionCost stats={stats} />{" "}
          {card.messages != null && (
            <span className="inline-flex shrink-0 items-center gap-1 tabular-nums">
              <MessageSquareIcon aria-hidden className="size-3" />
              <span aria-hidden>{count(card.messages)}</span>
              <span className="sr-only">{t("sidebar.sessionMessages", { count: card.messages })}</span>
            </span>
          )}{" "}
          {modelName && <span className={oneLine ? "shrink-0" : "min-w-0 truncate"}>{modelName}</span>}
        </span>{" "}
        <span className="ml-auto inline-flex shrink-0 items-center gap-2">
          {card.phase === "background" && <span className="text-running" aria-hidden>{t("sidebar.sessionBackground", { count: backgroundCount(live) })}</span>}
          {card.phase === "waiting" && <span className="text-primary" aria-hidden>{t("sidebar.sessionWaiting")}</span>}
          <time dateTime={date}><Ago iso={date} /></time>
        </span>
        </>}
      />
    </span>
  );
}

/** Um subagent aninhado na sessão que o criou; abre a conversa dele. */
function SubagentOption({ agent, child, models }: { agent: AgentKind; child: ActiveChild; models: ModelNames }) {
  const { t } = useTranslation();
  const title = child.title || t("sidebar.untitledSession");
  const last = child.recent?.at(-1)?.text.trim();
  return (
    <SessionMenu session={{ agent, id: child.id }}><ListboxItem
      value={sessionKey(agent, child.id)}
      data-flip-id={sessionKey(agent, child.id)}
      label={title}
      className="border-line data-highlighted:bg-muted data-selected:border-primary ms-4 flex min-w-0 flex-col gap-1 rounded-lg border px-2.5 py-2 text-left"
    >
      <span className="line-clamp-2 text-sm leading-snug font-medium">{title}</span>{" "}
      {last && <span className="text-muted-fg truncate text-xs" title={last}>{last}</span>}{" "}
      <span className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        {child.model && <span className="min-w-0 truncate" title={child.model}>{models(agent, child.model)}</span>}{" "}
        <time className="ml-auto shrink-0" dateTime={child.last_event_at}><Ago iso={child.last_event_at} /></time>
      </span>
    </ListboxItem></SessionMenu>
  );
}

/** Erros de ferramenta, tokens e duração numa linha; `null` sem nenhum deles. */
function sessionTip(stats: SessionStats, t: TFunction): string | null {
  const { input, output, cached = 0, cache_write = 0 } = stats.tokens;
  const span = stats.first_at && stats.last_at ? Date.parse(stats.last_at) - Date.parse(stats.first_at) : NaN;
  const parts = [
    stats.tool_errors > 0 && t("sidebar.sessionToolErrors", { count: stats.tool_errors }),
    input + output + cached + cache_write > 0 &&
      t("sidebar.sessionTokens", { value: `${count(input)} / ${count(cached + cache_write)} / ${count(output)}` }),
    Number.isFinite(span) && t("sidebar.sessionDuration", { value: elapsed(span) }),
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : null;
}

function SessionItems({ sessions: all, live, label, stateKey }: {
  sessions: LocalSession[];
  live: ReadonlyMap<string, ActiveSession>;
  label: string;
  stateKey: string;
}) {
  const { t: translate } = useTranslation();

  const flip = useFlip<HTMLDivElement>();
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  // Só para a idade máxima, em dias; os horários das linhas têm relógio próprio.
  const now = useNow(60_000);
  const { sessionMaxAge, sessionDetails } = useUserSettings();
  const maxAge = Number(sessionMaxAge);
  const keep = params.agent && params.sessionId ? { agent: params.agent, id: params.sessionId } : undefined;
  const { visible: recent, hidden } = recentSessions(all, maxAge, now, keep, live);
  // As vivas vêm antes do corte da página: nenhuma fica atrás de "mostrar mais".
  const sessions = sessionDetails === "compact" ? recent : sortSessions(recent, live);
  const phases = countPhases(sessions, live);
  const expanded = useSidebarState((s) => s.subtasks);
  const childrenOf = (session: LocalSession) => sessionSubagents(sessionDetails, live.get(sessionKey(session.agent, session.id)));
  const isOpen = (session: { agent: string; id: string }) => session.id === params.sessionId;
  const selected = sessions.findIndex((s) =>
    s.agent === params.agent && (isOpen(s) || childrenOf(s).some((child) => child.id === params.sessionId)));
  // Com um subagent aberto na tela, a sessão dele se expande para mostrá-lo.
  const selectedParent = selected >= 0 && !isOpen(sessions[selected]!)
    ? sessionKey(sessions[selected]!.agent, sessions[selected]!.id) : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(`session:${selectedParent}`, true);
  }, [selectedParent]);
  const page = useLimited(sessions, selected, phases.running + phases.background + phases.waiting);
  const stats = useSessionStatsMap().data;
  const models = useModelNames(new Set(sessionDetails !== "full" ? [] : page.visible
    .filter((s) => stats?.get(sessionKey(s.agent, s.id))?.models.length || childrenOf(s).some((child) => child.model))
    .map((s) => s.agent)));

  const heading = [
    translate("sidebar.sessionCount", { count: sessions.length }),
    phases.running > 0 && translate("sidebar.sessionsRunning", { count: phases.running }),
    phases.background > 0 && translate("sidebar.sessionsBackground", { count: phases.background }),
    phases.waiting > 0 && translate("sidebar.sessionsWaiting", { count: phases.waiting }),
  ].filter(Boolean).join(" · ");

  return (
    <Section title={heading} stateKey={stateKey} reveal={selected >= 0}>
            {sessions.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate("sidebar.noSessions")}</p> : (
              <Listbox
                ref={flip}
                aria-label={translate("sidebar.projectSessions", { name: label })}
                className="task-list"
                value={params.agent && params.sessionId ? `${params.agent}:${params.sessionId}` : null}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  if (value.startsWith(SUBTASKS_PREFIX)) {
                    const parent = value.slice(SUBTASKS_PREFIX.length);
                    setSubtasksOpen(parent, !expanded[parent]);
                    return;
                  }
                  for (const { agent, id } of sessions.flatMap((s) => [s, ...childrenOf(s).map((c) => ({ agent: s.agent, id: c.id }))])) {
                    if (sessionKey(agent, id) !== value) continue;
                    void navigate({ to: "/sessions/$agent/$sessionId", params: { agent, sessionId: id }, search: (s) => s });
                    return;
                  }
                }}
              >
                {page.visible.flatMap((session) => {
                  const title = session.title || translate("sidebar.untitledSession");
                  const key = sessionKey(session.agent, session.id);
                  const children = childrenOf(session);
                  const open = !!expanded[`session:${key}`];
                  const items = [
                    <SessionMenu key={key} session={session}>
                      <ListboxItem
                        value={`${session.agent}:${session.id}`}
                        data-flip-id={`${session.agent}:${session.id}`}
                        label={title}
                        className="border-line flex flex-col gap-1 rounded-lg border px-3 py-2 text-left data-highlighted:bg-muted data-selected:border-primary"
                      >
                        <SessionCardBody
                          session={session}
                          live={live.get(sessionKey(session.agent, session.id))}
                          stats={stats?.get(sessionKey(session.agent, session.id))}
                          models={models}
                        />
                      </ListboxItem>
                    </SessionMenu>,
                  ];
                  if (children.length > 0) {
                    items.push(
                      <NestedToggle
                        key={`${SUBTASKS_PREFIX}${key}`}
                        value={`${SUBTASKS_PREFIX}session:${key}`}
                        name={translate(open ? "sidebar.hideSubagents" : "sidebar.showSubagents", { count: children.length })}
                        total={children.length}
                        text={translate("sidebar.subagentCount", { count: children.length })}
                        open={open}
                      />,
                    );
                    if (open) items.push(...children.map((child) => <SubagentOption key={child.id} agent={session.agent} child={child} models={models} />));
                  }
                  return items;
                })}
              </Listbox>
            )}
            <ShowMore {...page} />
        {hidden > 0 && <p className="text-muted-fg px-1 text-xs">{translate("sidebar.oldSessionsHidden", { count: hidden, days: maxAge })}</p>}
    </Section>
  );
}

function useActiveRoots(project: Project) {
  const projects = useProjects().data ?? [];
  return (useTasks().data ?? []).filter((task) => !task.parent_id && !isSettled(task.status) &&
    projectOf(task.cwd, projects)?.id === project.id).length;
}

function StopProject({ project, dismiss }: { project: Project; dismiss: () => void }) {
  return <StopAllButton project={project} active={useActiveRoots(project)} dismiss={dismiss} />;
}

function ProjectActions({ project, stop }: { project: Project; stop: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const params = { projectId: project.id };
  const { update } = useProjectWorkspace(project.id);
  const active = useActiveRoots(project);
  return <>
    <MenuItem {...boardAction.item(() => void navigate({ to: "/board/$projectId", params }))}>{t("projectView.board")}</MenuItem>
    <MenuItem {...titleAction.item(() => void navigate({ to: "/board/$projectId", params, search: { view: "plan" } }))}>{t("plannedWork.title")}</MenuItem>
    <MenuItem {...taskFilesTitleAction.item(() => {
      update((state) => ({ ...state, filesOpen: true }));
      void navigate({ to: "/projects/$projectId", params });
    })}>{t("taskFiles.title")}</MenuItem>
    <MenuItem {...projectSettingsAction.item(() => void navigate({ to: "/projects/$projectId", params, hash: "project-settings" }))}>{t("contextMenu.projectSettings")}</MenuItem>
    <ExportTasksButton menu filter={{ project: project.id }} name={project.name} />
    <PauseProjectButton menu project={project} />
    <MenuItem {...buttonAction.item(stop, { disabled: !active })} className="text-failed">{t("stopAll.button")}</MenuItem>
  </>;
}
