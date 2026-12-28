import { useScope } from "@/lib/workspaces";
import { useProjectWorkspace } from "@/lib/task-workspace";
import { SessionMenu } from "@/components/menus/SessionMenu";
import { DesktopBadge } from "./DesktopBadge";
import { ToolWindowMenu } from "@/components/workbench/ToolWindowMenu";
import { memo, useEffect, useMemo, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { ActionButton } from "./ActionButton";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronRightIcon, CornerDownRightIcon, EllipsisIcon, FolderPlusIcon, FoldersIcon, HandIcon, HourglassIcon, MessageSquareIcon, MessageSquarePlusIcon, PinIcon, PlusIcon, SlidersHorizontalIcon, RotateCwIcon, TagIcon } from "lucide-react";
import { LocalGitSummary } from "./LocalGitSummary";
import { SidebarBacklogTree, useSidebarBacklog } from "./SidebarBacklog";
import { AGENT_LABEL, AGENT_SHORT_LABEL, activeCount, isSettled, succeeded, type ActiveSession, type AgentKind, type Project, type SessionStats, type Task, type TaskCounts, type TaskStatus, type TaskSummary } from "@/api";
import { awaitsPlan } from "@/lib/assistant";
import type { ActiveChild } from "@/bindings/core";
import { useNow } from "@/hooks/use-now";
import { conversationRoute } from "@/lib/chats";
import { useActiveChats, useChats, useChatSubtasks, useLabels, useModels, useProjectChats, useProjectGit, useProjects, useTaskCounts, useTasks } from "@/lib/daemon";
import { usePanel } from "@/lib/bottom-panel";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { taskHeading, taskName } from "@/lib/task-name";
import { setGroupOpen, setSectionCollapsed, setSessionAgent, setSubtasksOpen, setTaskLabel, setTaskPinnedOnly, useSidebarState } from "@/lib/sidebar-state";
import { aggregateStatus, childProgress, nestSubtasks, type ChildProgress } from "@/lib/task-tree";
import { ActionMenu } from "./menus/ActionMenu";

import { TaskMenu } from "./menus/TaskMenu";
import { terminalsQuery } from "@/lib/terminals";
import type { ActivityIndicator, SessionActivity } from "@/lib/user-settings";
import { age, basename, compactCount, count, dateTime, elapsed, localDay } from "@/lib/format";
import { trimPath } from "@/lib/paths";
import { projectOf } from "@/lib/projects";
import { folderItems, folderTree, type FolderNode } from "@/lib/project-tree";
import { sessionKey, useActiveSessions, useProjectSessions, useSessionStatsMap, type LocalSession } from "@/lib/sessions";
import { SessionCost } from "@/components/SessionStats";
import { backgroundCount, countPhases, liveSessions, modelLabel, recentSessions, sessionCard, sessionSubagents, sortSessions, type LivePhase } from "@/lib/sidebar-sessions";
import { useUserSettings } from "@/lib/settings-context";
import { isRunning, useJobs } from "@/lib/jobs";
import { TaskDuration } from "./LiveTime";
import { SidebarRow } from "./SidebarRow";
import { JobItem } from "./JobItem";
import { FILTERS, type Filter } from "@/router-search";
import { AddProjectDialog } from "./AddProjectDialog";
import { ProjectIcon } from "./ProjectIcon";
import { AgentChip, BrandDot, StatusDot } from "./StatusBadge";
import { TaskCli, TaskMark } from "./TaskFace";
import { LabelList } from "./TaskLabels";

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
  countSubtasks = false,
  activeChats: TaskSummary[] = [],
): Group[] {
  const group = (key: string, cwd: string, project?: Project): Group =>
    ({ key, project, cwd, tasks: [], sessions: [], activeTasks: 0, activeSessions: 0 });
  const registered = new Map<string, Group>(
    projects.map((p) => [p.id, group(p.id, p.path, p)]),
  );
  const outside = new Map<string, Group>();
  const shown = new Set(applyFilter(tasks, filter, extra));
  for (const task of tasks) {
    const project = projectOf(task.origin_dir ?? task.cwd, projects);
    let target = project && registered.get(project.id);
    if (!target) {
      const cwd = trimPath(task.cwd);
      target = outside.get(cwd);
      if (!target) outside.set(cwd, (target = group(`cwd:${cwd}`, cwd)));
    }
    if (shown.has(task)) target.tasks.push(task);
    // O selo do projeto segue "Contar subtarefas", como o filtro "Ativas" do topo.
    if (!isSettled(task.status) && (countSubtasks || !task.parent_id)) target.activeTasks++;
  }
  for (const chat of activeChats) {
    const target = registered.get(projectOf(chat.worktree?.repo ?? chat.cwd, projects)?.id ?? "");
    if (target && (countSubtasks || !chat.parent_id)) target.activeTasks++;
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

/**
 * Trocar de conversa ou de tela não redesenha a barra: ela, os projetos e as linhas são `memo`, e cada parte lê da
 * rota só o que usa (o item dela que está aberto). Uma propriedade nova destes componentes precisa manter a identidade.
 */
export const ProjectSidebar = memo(function ProjectSidebar({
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
  const scope = useScope();
  const collapsed = useSidebarState(s => scope.scope.startsWith("workspace:") && !!s.collapsed[scope.scope]);
  const tasks = useTasks(true, scope.param);
  const counts = useTaskCounts(undefined, scope.param);
  const projects = useProjects();
  const filter = useSearch({ from: "__root__", select: (s) => s.filter }) ?? "all";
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
  const local = useMemo(() => (sessions.data?.sessions ?? []).filter(
    (s) => (agent === "all" || s.agent === agent) && (settings.showTaskSessions || !s.task_id),
  ), [sessions.data, agent, settings.showTaskSessions]);
  // Sem as contagens do daemon, conta o que já veio, com o mesmo critério do topo.
  const chats = useChats(settings.countChats, scope.param).data;
  const delegated = useChatSubtasks().data;
  const delegatedHere = (delegated ?? []).filter((t) => scope.includes(projectOf(t.origin_dir ?? t.cwd, projects.data ?? [])?.id));
  const countable = [...(tasks.data ?? []), ...(settings.countChats ? [...(chats ?? []), ...delegatedHere] : [])]
    .filter((t) => settings.countSubtasks || !t.parent_id);
  const activeChats = useActiveChats().data;
  const terminals = useQuery(terminalsQuery);
  const now = useNow(30_000);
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
  const inScope = scope.includes;
  const list = useMemo(() => {
    const live = new Set(
      (terminals.data ?? []).filter((term) => term.exit_code == null && term.session_id).map((term) => `${term.agent}:${term.session_id}`),
    );
    const isSessionActive = (s: LocalSession) =>
      live.has(`${s.agent}:${s.id}`) ||
      (sessionActivity === "recent" && !s.archived && now - s.updated_at_ms < RECENT_SESSION_MS);
    return groups(projects.data ?? [], tasks.data ?? [], filter, extra, local, isSessionActive, i18n.resolvedLanguage, settings.countSubtasks,
      settings.countChats ? activeChats : undefined)
      .filter((group) => inScope(group.project?.id));
  }, [projects.data, tasks.data, filter, extra, local, terminals.data, sessionActivity, now, i18n.resolvedLanguage, settings.countSubtasks, settings.countChats, activeChats, inScope]);
  // Só o que está aberto e aparece na barra; uma conversa avulsa não é item daqui e não muda nada.
  const selection = useParams({ strict: false, select: ({ taskId, agent, sessionId }) => {
    if (taskId) return list.some((group) => group.tasks.some((task) => task.id === taskId)) ? taskId : undefined;
    if (!agent || !sessionId) return undefined;
    return list.some((group) => group.sessions.some((s) => s.id === sessionId && s.agent === agent)) ? `${agent}:${sessionId}` : undefined;
  } });
  const selected = selection === undefined ? undefined : list.find((group) =>
    group.tasks.some((task) => task.id === selection) || group.sessions.some((s) => `${s.agent}:${s.id}` === selection));
  const registered = list.filter((group) => group.project);
  const tree = settings.sidebarFolders
    ? folderTree(registered.map((item) => ({ item, path: item.cwd, name: item.project!.name })), i18n.resolvedLanguage)
    : undefined;
  const openFolders = registered.length <= OPEN_FOLDERS_UP_TO;
  const renderGroup = (group: Group) => (
    <ProjectGroup
      key={group.key}
      group={group}
      filtered={isFiltered(filter, extra)}
      indicator={indicator}
      live={liveByKey}
      initiallyOpen={group === (selected ?? list[0])}
      selection={group === selected ? selection : undefined}
    />
  );
  const renderLevel = (node: FolderNode<Group>): ReactNode => (
    <>
      {node.own.map(renderGroup)}
      {node.folders.map((folder) => {
        const inside = folderItems(folder);
        return (
          <FolderGroup key={folder.path} folder={folder} groups={inside} indicator={indicator} initiallyOpen={openFolders}
            selection={selected && inside.includes(selected) ? selected.key : undefined}>
            {renderLevel(folder)}
          </FolderGroup>
        );
      })}
      {node.items.map(renderGroup)}
    </>
  );
  const noProjects = projects.isSuccess && projects.data.length === 0;

  const activeFilters = Number(pinnedOnly) + Number(!!label);
  const extraFilters = (
    <div className="flex flex-wrap items-center gap-1.5">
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
          <SelectTrigger aria-label={t("sidebar.labelFilter")} title={t("sidebar.labelFilter")} className="min-w-24 flex-1 justify-between text-xs">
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
  );
  return (
    <aside aria-label={t("sidebar.projects")} data-sidebar-density={settings.sidebarDensity}
      data-title-lines={settings.sidebarTitleLines} className="flex min-h-0 min-w-0 flex-col">
      {pluginLinks}
      <div className="space-y-1.5 border-b border-line px-2 py-2">
        <div className="flex items-center justify-between gap-1">
          <div className="flex min-w-0 items-center gap-1">
            {scope.scope.startsWith("workspace:") && (
              <Button className="size-6 p-0" aria-expanded={!collapsed}
                aria-label={t(collapsed ? "ws.expand" : "ws.collapse")} onClick={() => setSectionCollapsed(scope.scope, !collapsed)}>
                <ChevronRightIcon aria-hidden className={collapsed ? "size-4" : "size-4 rotate-90"} />
              </Button>
            )}
            <h2 className="truncate text-sm font-semibold">{t("sidebar.projects")}</h2>
            {scope.scope.startsWith("workspace:") && (
              <Button aria-label={t("ws.chat")} title={t("ws.chat")} disabled={disabled}
                render={<Link to="/chat" search={{ workspace: scope.scope.slice("workspace:".length) }} />}
                className="size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none hover:bg-muted">
                <MessageSquarePlusIcon aria-hidden className="size-3.5" />
              </Button>
            )}
          </div>
          <div className="flex items-center gap-0.5">
            {!settings.sidebarFilters && (
              <Popover>
                <PopoverTrigger aria-label={t("sidebar.moreFilters")} title={t("sidebar.moreFilters")}
                  className={cx("h-7 gap-1 border-transparent bg-transparent px-1.5 shadow-none hover:bg-muted aria-expanded:bg-muted",
                    activeFilters > 0 && "bg-primary/10 text-primary")}>
                  <SlidersHorizontalIcon aria-hidden className="size-3.5" />
                  {activeFilters > 0 && <span className="text-xs tabular-nums">{count(activeFilters)}</span>}
                </PopoverTrigger>
                <PopoverContent align="start" className="flex w-72 max-w-[90vw] flex-col gap-2">
                  <PopoverTitle>{t("sidebar.moreFilters")}</PopoverTitle>
                  {extraFilters}
                </PopoverContent>
              </Popover>
            )}
            {!noProjects && (
              <Button
                aria-label={t("sidebar.refreshSessions")}
                title={t("sidebar.refreshSessions")}
                onClick={() => sessions.refetch()} disabled={sessions.isFetching}
                className="size-7 border-transparent bg-transparent p-0 shadow-none hover:bg-muted"
              >
                <RotateCwIcon aria-hidden className="size-3.5" />
              </Button>
            )}
            <AddProjectDialog disabled={disabled} />
            <ToolWindowMenu id="projects" />
          </div>
        </div>
        <SegmentedControl
          aria-label={t("sidebar.filterTasks")}
          value={filter}
          onValueChange={(value) =>
            value && navigate({ to: ".", search: (s) => ({ ...s, filter: value as Filter }) })
          }
          className="av-task-filters h-auto w-full flex-wrap"
        >
          <SegmentedControlIndicator />
          {FILTERS.map((f) => {
            const total = (pinnedOnly || label ? undefined : filterCount(counts.data, f, !settings.countSubtasks))
              ?? (f === "yours" ? null : applyFilter(countable, f, extra).length);
            return (
              <SegmentedControlItem key={f} value={f} className="flex-auto gap-1 px-1 text-xs">
                {t(`sidebar.taskFilter.${f}`)}
                {total != null && (
                  <span aria-hidden data-wide-count={total >= 100 ? "" : undefined}
                    className="text-muted-fg tabular-nums" title={count(total)}>{compactCount(total)}</span>
                )}
              </SegmentedControlItem>
            );
          })}
        </SegmentedControl>
        {settings.sidebarFilters && extraFilters}
      </div>

      <div className="relative min-h-0 flex-1 overflow-y-auto overscroll-y-contain px-1.5 pb-2">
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
        {!collapsed && tree && renderLevel(tree)}
        {!collapsed && (tree ? list.filter((group) => !group.project) : list).map(renderGroup)}
        {!collapsed && tasks.hasNextPage && (
          <Button
            onClick={() => void tasks.fetchNextPage()} disabled={tasks.isFetchingNextPage}
            className="w-full text-xs"
          >
            {t(tasks.isFetchingNextPage ? "sidebar.loadingOlderTasks" : "sidebar.loadOlderTasks")}
          </Button>
        )}
      </div>
    </aside>
  );
});

/** Até quantos projetos as pastas começam abertas; acima disso, o usuário abre as que usa. */
const OPEN_FOLDERS_UP_TO = 12;

/** Uma pasta do disco com projetos dentro (`lib/project-tree.ts`). Recolhida, soma a atividade de todos. */
function FolderGroup({ folder, groups, indicator, initiallyOpen, selection, children }: {
  folder: FolderNode<Group>;
  groups: Group[];
  indicator: ActivityIndicator;
  initiallyOpen: boolean;
  /** Projeto selecionado aqui dentro; ao mudar, a pasta se expande para mostrá-lo. */
  selection?: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const key = `dir:${folder.path}`;
  const open = useSidebarState((s) => s.open[key]) ?? initiallyOpen;
  useEffect(() => {
    if (selection) setGroupOpen(key, true);
  }, [selection, key]);
  const total = {
    activeTasks: groups.reduce((sum, g) => sum + g.activeTasks, 0),
    activeSessions: groups.reduce((sum, g) => sum + g.activeSessions, 0),
  };
  return (
    <Collapsible open={open} onOpenChange={(next) => setGroupOpen(key, next)} className="border-line border-b py-0.5 last:border-0">
      <CollapsibleTrigger aria-label={t("sidebar.folder", { name: folder.name })} title={folder.path}
        className="group hover:bg-muted/60 flex w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 py-1 text-left">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <FoldersIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
        <span className="text-muted-fg min-w-0 flex-1 truncate text-xs font-semibold">{folder.name}</span>
        {!open && <Activity group={total} indicator={indicator} />}
        <span title={t("sidebar.folderProjects", { count: groups.length })} className="text-muted-fg shrink-0 text-xs tabular-nums">
          {count(groups.length)}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="border-line ms-2.5 border-s ps-1">{children}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

const ProjectGroup = memo(function ProjectGroup({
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
  const { sidebarGit } = useUserSettings();
  const { project, cwd } = group;
  const name = project?.name ?? basename(cwd);
  const saved = useSidebarState((s) => s.open[group.key]);
  const open = saved ?? initiallyOpen;
  const setOpen = (next: boolean) => setGroupOpen(group.key, next);
  useEffect(() => {
    if (selection) setGroupOpen(group.key, true);
  }, [selection, group.key]);
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="border-line border-b py-1 last:border-0">
      <ActionMenu extra={project && <ProjectShortcuts project={project} />} className="group/header hover:bg-muted/60 flex items-center gap-1 rounded-md pr-1"
        target={{ kind: "project", project, cwd }}>
        <CollapsibleTrigger aria-label={t("sidebar.project", { name })} title={cwd} className="group min-w-0 flex-1 gap-1.5 px-1.5 py-1.5 text-left">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <ProjectIcon name={name} dim={!project} className="size-4" />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{name}</span>
            {project ? sidebarGit && <GitSummary project={project} live={open} /> : (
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
      {/* O padding fica dentro: na caixa animada, ele seria o piso da altura e o cartão daria um pulo no fim. */}
      <CollapsiblePanel>
        <div className="space-y-1 ps-2 pb-1">
          <GroupItems group={group} live={live} filtered={filtered} label={project ? name : cwd} />
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
});

export function GitSummary({ project, live = true }: { project: Project; live?: boolean }) {
  const git = useProjectGit(project.id, live).data;
  return <LocalGitSummary project={project} git={git} />;
}

function Activity({ group, indicator }: { group: Pick<Group, "activeTasks" | "activeSessions">; indicator: ActivityIndicator }) {
  const { t } = useTranslation();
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
            {count(item.count)}
          </span>
        ),
      )}
    </span>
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

function SidebarDate({ iso }: { iso: string }) {
  const { sidebarDates } = useUserSettings();
  const now = useNow(60_000);
  if (sidebarDates === "hidden") return null;
  return <time className="ms-auto shrink-0 tabular-nums" dateTime={iso} title={dateTime(iso)}>
    {sidebarDates === "full" ? localDay(iso) : age(iso, now)}
  </time>;
}

function EntryMenu({ name }: { name: string }) {
  const { t } = useTranslation();
  const label = t("sidebar.entryOptions", { name });
  return (
    <MenuTrigger aria-label={label} title={label}
      onKeyDown={(event) => {
        // A lista não deve abrir a opção destacada enquanto o foco está no menu da linha.
        if (["Enter", " ", "ArrowDown", "ArrowUp"].includes(event.key)) event.stopPropagation();
      }}
      className="av-entry-menu text-muted-fg hover:text-fg absolute end-1 top-1 size-6 border-transparent bg-transparent p-0 shadow-none">
      <EllipsisIcon aria-hidden className="size-3.5" />
    </MenuTrigger>
  );
}

const quickAction = "size-6 shrink-0 border-transparent bg-transparent p-0 text-muted-fg shadow-none hover:bg-muted hover:text-fg";

function ProjectShortcut({ project, chat }: { project: Project; chat?: boolean }) {
  const { t } = useTranslation();
  const name = t(chat ? "sidebar.newChat" : "sidebar.newTask", { name: project.name });
  return <ActionButton id={chat ? "go.newChat" : "project.delegate"} icon={PlusIcon} iconOnly
    target={{ kind: "project", project, cwd: project.path }} className={quickAction} label={name} hint={name} />;
}

function SessionFilter() {
  const { t } = useTranslation();
  const agent = useSidebarState(s => s.agent);
  return (
    <Select value={agent} onValueChange={(value) => { if (value) setSessionAgent(value); }}
      items={SESSION_FILTERS.map(value => ({ value, label: value === "all" ? t("sidebar.allSessions") : AGENT_SHORT_LABEL[value] }))}>
      <SelectTrigger aria-label={t("sidebar.sessionScope")} title={t("sidebar.sessionScope")}
        className={cx("h-6 min-w-0 max-w-24 gap-1 border-transparent bg-transparent px-1 text-xs shadow-none hover:bg-muted",
          agent === "all" ? "text-muted-fg" : "text-primary bg-primary/10")}>
        <SelectValue className="truncate" />
      </SelectTrigger>
      <SelectContent>
        {SESSION_FILTERS.map(value => (
          <SelectItem key={value} value={value}>
            {value === "all" ? t("sidebar.allSessions") : <><BrandDot brand={AGENT_BRAND[value]} />{AGENT_LABEL[value]}</>}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function Section({ title, stateKey, reveal, children, action }: {
  title: string; stateKey: string; reveal: boolean; children: ReactNode; action?: ReactNode;
}) {
  const collapsed = useSidebarState((s) => !!s.collapsed[stateKey]);
  useEffect(() => {
    if (reveal) setSectionCollapsed(stateKey, false);
  }, [reveal, stateKey]);
  return (
    <Collapsible open={!collapsed} onOpenChange={(open) => setSectionCollapsed(stateKey, !open)}>
      <div className="flex min-w-0 items-center gap-1">
        <CollapsibleTrigger title={title} className="group text-muted-fg hover:text-fg flex min-h-6 min-w-0 flex-1 items-center gap-1 px-1 text-left text-xs font-medium">
          <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
          <span className="min-w-0 flex-1 truncate">{title}</span>
        </CollapsibleTrigger>
        {action}
      </div>
      <CollapsiblePanel>
        <div className="space-y-1 pt-0.5">{children}</div>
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
        <Button onClick={more} className="flex-1 text-xs">
          {t("sidebar.showMore", { count: remaining })}
        </Button>
      )}
      {less && (
        <Button onClick={less} className="flex-1 text-xs">
          {t("sidebar.showLess")}
        </Button>
      )}
    </div>
  );
}

const GroupItems = memo(function GroupItems({ group, live, filtered, label }: { group: Group; live: ReadonlyMap<string, ActiveSession>; filtered: boolean; label: string }) {
  const { project } = group;
  return (
    <>
      {project && <ChatItems project={project} label={label} stateKey={`${group.key}:chats`} />}
      <TaskItems project={project} tasks={group.tasks} filtered={filtered} label={label} stateKey={`${group.key}:tasks`} />
      {project && <BacklogItems project={project} label={label} stateKey={`${group.key}:backlog`} />}
      {project && <SessionItems sessions={group.sessions} live={live} label={label} stateKey={`${group.key}:sessions`} />}
    </>
  );
});

const EMPTY_TASKS: Task[] = [];

/**
 * As conversas avulsas (os chats do usuário) abertas na pasta do projeto, filtradas pelo daemon. Ficam numa seção
 * própria, que se comporta como a de tarefas: fixadas primeiro, os mesmos filtros e o que cada uma delegou
 * dentro dela. Clicar abre a conversa na tela de chat. O atalho de novo chat aparece mesmo sem conversas.
 */
function ChatItems({ project, label, stateKey }: { project: Project; label: string; stateKey: string }) {
  const { t } = useTranslation();
  const mine = useProjectChats(project.id).data ?? EMPTY_TASKS;
  const delegated = useChatSubtasks().data ?? EMPTY_TASKS;
  const filter = useSearch({ from: "__root__", select: (s) => s.filter }) ?? "all";
  const pinnedOnly = useSidebarState((s) => s.pinnedOnly);
  const tag = useSidebarState((s) => s.label);
  const expanded = useSidebarState((s) => s.subtasks);
  const nested = useMemo(() => {
    const ids = new Set(mine.map((chat) => chat.id));
    const all = [...mine, ...delegated.filter((task) => ids.has(task.root_id ?? task.parent_id ?? ""))];
    return nestSubtasks(applyFilter(all, filter, { pinnedOnly, label: tag }).sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned)));
  }, [mine, delegated, filter, pinnedOnly, tag]);
  const { tabs, active, open } = usePanel();
  const routed = useParams({ strict: false, select: ({ taskId }) =>
    taskId && nested.some((n) => n.task.id === taskId || n.subtasks.some((sub) => sub.id === taskId)) ? taskId : undefined });
  const tab = open ? tabs.find((item) => item.id === active) : undefined;
  const shown = routed ?? (tab?.kind === "chat" ? tab.taskId : undefined);
  const selected = nested.findIndex((n) => n.task.id === shown || n.subtasks.some((sub) => sub.id === shown));
  const selectedParent = selected >= 0 && nested[selected]!.task.id !== shown ? nested[selected]!.task.id : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(selectedParent, true);
  }, [selectedParent]);
  const page = useLimited(nested, selected);
  if (mine.length === 0) return (
    <div className="text-muted-fg flex items-center justify-between ps-5 text-xs font-medium">
      {t("sidebar.chatCount", { count: 0 })}
      <ProjectShortcut project={project} chat />
    </div>
  );
  return (
    <Section title={t("sidebar.chatCount", { count: nested.length })} stateKey={stateKey} reveal={selected >= 0}
      action={<ProjectShortcut project={project} chat />}>
      {nested.length === 0 ? <p className="text-muted-fg px-1 text-xs">{t("sidebar.noMatchingChats")}</p> : (
        <ul aria-label={t("sidebar.projectChats", { name: label })} className="flex flex-col gap-0.5">
          {page.visible.flatMap(({ task: chat, subtasks }) => {
            const rows = [<ChatRow key={chat.id} chat={chat} current={chat.id === shown} />];
            if (subtasks.length === 0) return rows;
            const unfolded = !!expanded[chat.id];
            rows.push(<ChatSubtasksToggle key={`${SUBTASKS_PREFIX}${chat.id}`} chat={chat} subtasks={subtasks} open={unfolded} />);
            if (unfolded) rows.push(...subtasks.map((sub) => <ChatRow key={sub.id} chat={sub} current={sub.id === shown} nested />));
            return rows;
          })}
        </ul>
      )}
      <ShowMore {...page} />
    </Section>
  );
}

/** A linha "↳ N" de um chat que delegou: o mesmo desenho da lista de tarefas, num botão. */
function ChatSubtasksToggle({ chat, subtasks, open }: { chat: Task; subtasks: Task[]; open: boolean }) {
  const { t } = useTranslation();
  const status = aggregateStatus(subtasks) ?? "completed";
  const state = t(`task.status.${status}`);
  return (
    <li className="ms-4">
      <Button
        aria-expanded={open}
        aria-label={t(open ? "sidebar.hideSubtasks" : "sidebar.showSubtasks", { count: subtasks.length, status: state })}
        onClick={() => setSubtasksOpen(chat.id, !open)}
        className="text-muted-fg hover:text-fg hover:bg-muted h-auto w-full justify-start gap-1.5 rounded-lg border-transparent bg-transparent px-2 py-0.5 text-xs font-normal shadow-none"
      >
        <ChevronRightIcon aria-hidden className={cx("size-3 shrink-0", open && "rotate-90")} />
        <CornerDownRightIcon aria-hidden className="size-3 shrink-0" />
        <span className="tabular-nums">{count(subtasks.length)}</span>
        <StatusDot status={status} title={state} />
        <span className="truncate">{t("sidebar.subtaskCount", { count: subtasks.length })}</span>
      </Button>
    </li>
  );
}

const ChatRow = memo(function ChatRow({ chat, current, nested = false }: { chat: Task; current: boolean; nested?: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  // A orquestração sem plano aprovado tem worktree aberta, mas nada para revisar (ADR 0076).
  const planning = succeeded(chat.status) && awaitsPlan(chat);
  const state = t(planning ? "orch.noPlan" : `task.status.${chat.status}`);
  return (
    <li className={cx("av-entry relative", nested && "ms-4")}>
      <TaskMenu task={chat}>
        <Button
          onClick={() => void navigate({ to: conversationRoute(chat), params: { taskId: chat.id }, search: (s) => s })}
          aria-current={current ? "true" : undefined}
          data-settled={isSettled(chat.status) ? "true" : undefined}
          title={taskName(chat)}
          className="av-sidebar-row av-sidebar-chat h-auto w-full justify-start rounded-md border-transparent bg-transparent text-left font-normal shadow-none"
        >
          <SidebarRow
            mark={<TaskMark task={chat} metadata />}
            title={<><PinnedMark task={chat} />{taskName(chat)}</>}
            extra={<RowState task={chat} />}
            meta={<>
              <StatusDot status={planning ? "waiting" : chat.status} title={state} />
              <span className="sr-only">{state}: </span>
              <TaskCli task={chat} variant="short" />{" "}
              {/* Fora do chat dela (um filtro o escondeu), a subtarefa diz o que é. */}
              {chat.parent_id && !nested && <SubtaskMark />}{" "}
              <span className="av-chat-time ml-auto shrink-0 tabular-nums">
                {isSettled(chat.status) ? <SidebarDate iso={chat.created_at} /> : <TaskDuration task={chat} />}
              </span>
            </>}
          />
        </Button>
        <EntryMenu name={taskName(chat)} />
      </TaskMenu>
    </li>
  );
});

function PinnedMark({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.pinned) return null;
  return (
    <>
      <PinIcon aria-hidden className="text-primary me-1 inline size-3 align-[-1px]" />
      <span className="sr-only">{t("sidebar.pinned")} </span>
    </>
  );
}

/** As etiquetas e por que a conversa parou (falha, entrega retida), entre o título e os metadados da linha. */
function RowState({ task }: { task: Task }) {
  const { t } = useTranslation();
  return (
    <>
      <LabelList labels={task.labels} />{" "}
      {task.status === "failed" && task.failure && (
        <span className="text-failed ps-4 text-xs">{t(`failure.${task.failure}.title`)} </span>
      )}
      {task.status === "blocked" && <span className="text-blocked ps-4 text-xs">{t("task.status.blocked")} </span>}
    </>
  );
}

function SubtaskMark() {
  const { t } = useTranslation();
  return (
    <span className="inline-flex shrink-0 items-center gap-1">
      <CornerDownRightIcon aria-hidden className="size-3" />
      {t("sidebar.subtask")}
    </span>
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

function TaskItems({ project, tasks, filtered, label, stateKey }: { project?: Project; tasks: Task[]; filtered: boolean; label: string; stateKey: string }) {
  const { t: translate } = useTranslation();
  // Só a tarefa desta lista: abrir a de outro projeto, ou uma conversa avulsa, não redesenha esta.
  const current = useParams({ strict: false, select: ({ taskId }) => taskId && tasks.some((task) => task.id === taskId) ? taskId : undefined });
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
  const selected = nested.findIndex((n) => n.task.id === current || n.subtasks.some((s) => s.id === current));
  const selectedParent = selected >= 0 && nested[selected]!.task.id !== current ? nested[selected]!.task.id : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(selectedParent, true);
  }, [selectedParent]);
  const page = useLimited(nested, selected);

  return (
    <Section title={translate("sidebar.taskCount", { count: nested.length })} stateKey={stateKey} reveal={selected >= 0}
      action={project && <ProjectShortcut project={project} />}>
        {tasks.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate(filtered ? "sidebar.noMatchingTasks" : "sidebar.noTasks")}</p> : (
          <Listbox
            ref={flip}
            aria-label={translate("sidebar.projectTasks", { name: label })}
            className="task-list"
            value={current ?? null}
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

const TaskOption = memo(function TaskOption({ task: t, progress, nested = false }: { task: Task; progress?: ChildProgress; nested?: boolean }) {
  const { t: translate } = useTranslation();
  return (
    <TaskMenu task={t}>
      <div className={cx("av-entry relative min-w-0", nested && "ms-4")}>
        <ListboxItem
          value={t.id}
          label={taskName(t)}
          title={taskHeading(t)}
          data-flip-id={t.id}
          data-settled={isSettled(t.status) ? "true" : undefined}
          className="av-enter av-sidebar-row group flex w-full min-w-0 flex-col rounded-md text-left"
        >
          <SidebarRow
            mark={<TaskMark task={t} metadata />}
            title={<><PinnedMark task={t} />{taskHeading(t)}</>}
            extra={<>
              <RowState task={t} />
              {t.status === "waiting" && <WaitingProgress progress={progress} />}{" "}
            </>}
            meta={<>
              <StatusDot status={t.status} title={translate(`task.status.${t.status}`)} />
              <span className="sr-only">{translate(`task.status.${t.status}`)}: </span>
              <TaskCli task={t} variant="plain" />{" "}
              {t.role && <span className="min-w-0 truncate capitalize">{t.role}</span>}{" "}
              {/* Aninhada, a subtarefa já está sob a linha "↳ N subtarefas"; o selo só vale solta (filtros). */}
              {t.parent_id && !nested && <SubtaskMark />}{" "}
              {t.turns > 1 && <span className="shrink-0 tabular-nums">{translate("sidebar.turnCount", { count: t.turns })}</span>}{" "}
              <span className="ml-auto shrink-0 tabular-nums">
                {isSettled(t.status) ? <SidebarDate iso={t.created_at} /> : <TaskDuration task={t} />}
              </span>
            </>}
          />
        </ListboxItem>
        <EntryMenu name={taskName(t)} />
      </div>
    </TaskMenu>
  );
});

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
  return useMemo(() => {
    const catalog = { codex, omp, agy } as const;
    return (agent, id) => modelLabel(id, agent === "claude_code" ? undefined : catalog[agent]);
  }, [codex, omp, agy]);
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
          <SidebarDate iso={date} />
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
      className="av-sidebar-row ms-4 flex min-w-0 flex-col gap-1 rounded-md text-left"
    >
      <span className="av-sidebar-title text-sm leading-snug font-medium">{title}</span>{" "}
      {last && <span className="text-muted-fg truncate text-xs" title={last}>{last}</span>}{" "}
      <span className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        {child.model && <span className="min-w-0 truncate" title={child.model}>{models(agent, child.model)}</span>}{" "}
        <SidebarDate iso={child.last_event_at} />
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

const SessionOption = memo(function SessionOption({ session, live, stats, models }: {
  session: LocalSession;
  live: ActiveSession | undefined;
  stats: SessionStats | undefined;
  models: ModelNames;
}) {
  const { t } = useTranslation();
  const title = session.title || t("sidebar.untitledSession");
  const value = sessionKey(session.agent, session.id);
  return (
    <SessionMenu session={session}>
      <div className="av-entry relative min-w-0">
        <ListboxItem
          title={title}
          value={value}
          data-flip-id={value}
          label={title}
          className="av-sidebar-row flex w-full min-w-0 flex-col rounded-md text-left"
        >
          <SessionCardBody session={session} live={live} stats={stats} models={models} />
        </ListboxItem>
        <EntryMenu name={title} />
      </div>
    </SessionMenu>
  );
});

function SessionItems({ sessions: all, live, label, stateKey }: {
  sessions: LocalSession[];
  live: ReadonlyMap<string, ActiveSession>;
  label: string;
  stateKey: string;
}) {
  const { t: translate } = useTranslation();

  const flip = useFlip<HTMLDivElement>();
  const agent = useParams({ strict: false, select: (p) => p.agent });
  const sessionId = useParams({ strict: false, select: (p) => p.sessionId });
  const navigate = useNavigate();
  // Só para a idade máxima, em dias; os horários das linhas têm relógio próprio.
  const now = useNow(60_000);
  const { sessionMaxAge, sessionDetails } = useUserSettings();
  const maxAge = Number(sessionMaxAge);
  const keep = agent && sessionId ? { agent, id: sessionId } : undefined;
  const { visible: recent, hidden } = recentSessions(all, maxAge, now, keep, live);
  // As vivas vêm antes do corte da página: nenhuma fica atrás de "mostrar mais".
  const sessions = sessionDetails === "compact" ? recent : sortSessions(recent, live);
  const phases = countPhases(sessions, live);
  const expanded = useSidebarState((s) => s.subtasks);
  const childrenOf = (session: LocalSession) => sessionSubagents(sessionDetails, live.get(sessionKey(session.agent, session.id)));
  const isOpen = (session: { agent: string; id: string }) => session.id === sessionId;
  const selected = sessions.findIndex((s) =>
    s.agent === agent && (isOpen(s) || childrenOf(s).some((child) => child.id === sessionId)));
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
    <Section title={heading} stateKey={stateKey} reveal={selected >= 0} action={<SessionFilter />}>
            {sessions.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate("sidebar.noSessions")}</p> : (
              <Listbox
                ref={flip}
                aria-label={translate("sidebar.projectSessions", { name: label })}
                className="task-list"
                value={agent && sessionId ? `${agent}:${sessionId}` : null}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  if (value.startsWith(SUBTASKS_PREFIX)) {
                    const parent = value.slice(SUBTASKS_PREFIX.length);
                    setSubtasksOpen(parent, !expanded[parent]);
                    return;
                  }
                  for (const item of sessions.flatMap((s) => [s, ...childrenOf(s).map((c) => ({ agent: s.agent, id: c.id }))])) {
                    if (sessionKey(item.agent, item.id) !== value) continue;
                    void navigate({ to: "/sessions/$agent/$sessionId", params: { agent: item.agent, sessionId: item.id }, search: (s) => s });
                    return;
                  }
                }}
              >
                {page.visible.flatMap((session) => {
                  const key = sessionKey(session.agent, session.id);
                  const children = childrenOf(session);
                  const open = !!expanded[`session:${key}`];
                  const items = [
                    <SessionOption key={key} session={session} live={live.get(key)} stats={stats?.get(key)} models={models} />,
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

/** Atalhos de navegação do projeto que não são ações do catálogo: o planejamento e os arquivos abertos. */
function ProjectShortcuts({ project }: { project: Project }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const params = { projectId: project.id };
  const { update } = useProjectWorkspace(project.id);
  return <>
    <MenuItem onSelect={() => void navigate({ to: "/board/$projectId", params, search: { view: "plan" } })}>{t("plannedWork.title")}</MenuItem>
    <MenuItem onSelect={() => {
      update((state) => ({ ...state, filesOpen: true }));
      void navigate({ to: "/projects/$projectId", params });
    }}>{t("taskFiles.title")}</MenuItem>
  </>;
}
