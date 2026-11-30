import { ToolWindowMenu } from "@/components/workbench/ToolWindowMenu";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router";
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
import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronRightIcon, CopyIcon, CornerDownRightIcon, EllipsisIcon, FolderIcon, FolderPlusIcon, FolderXIcon, LayoutDashboardIcon, PinIcon, RotateCwIcon, TagIcon } from "lucide-react";
import { LocalGitSummary } from "./LocalGitSummary";
import { SidebarBacklogTree, useSidebarBacklog } from "./SidebarBacklog";
import { AGENT_LABEL, AGENT_SHORT_LABEL, isTerminal, type Project, type Task, type TaskCounts } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useAddProject, useLabels, useProjectGit, useProjects, useRemoveProject, useTaskCounts, useTasks } from "@/lib/daemon";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { taskName } from "@/lib/task-name";
import { setGroupOpen, setSectionCollapsed, setSessionAgent, setSubtasksOpen, setTaskLabel, setTaskPinnedOnly, useSidebarState } from "@/lib/sidebar-state";
import { aggregateStatus, nestSubtasks } from "@/lib/task-tree";
import { terminalsQuery } from "@/lib/terminals";
import type { ActivityIndicator, SessionActivity } from "@/lib/user-settings";
import { basename, count, duration, relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { sessionKey, useProjectSessions, useSessionStatsMap, type LocalSession } from "@/lib/sessions";
import { SessionCost } from "@/components/SessionStats";
import { recentSessions } from "@/lib/sidebar-sessions";
import { useUserSettings } from "@/lib/settings-context";
import { isRunning, useJobs } from "@/lib/jobs";
import { JobItem } from "./JobItem";
import { FILTERS, type Filter } from "@/router-search";
import { AddProjectDialog } from "./AddProjectDialog";
import { AgentChip, BrandDot, StatusDot } from "./StatusBadge";
import { LabelList } from "./TaskLabels";

/** Filtros da lateral guardados em `av.sidebar`, somados ao filtro de estado da URL. */
export type TaskListFilter = { pinnedOnly?: boolean; label?: string | null };

export function applyFilter(tasks: Task[], filter: Filter, { pinnedOnly, label }: TaskListFilter = {}): Task[] {
  return tasks.filter((t) =>
    (filter === "active" ? !isTerminal(t.status) : filter !== "failed" || t.status === "failed") &&
    (!pinnedOnly || !!t.pinned) &&
    (!label || !!t.labels?.includes(label)),
  );
}

export function isFiltered(filter: Filter, { pinnedOnly, label }: TaskListFilter = {}): boolean {
  return filter !== "all" || !!pinnedOnly || !!label;
}

export function filterCount(counts: TaskCounts | undefined, filter: Filter): number | undefined {
  if (!counts) return undefined;
  if (filter === "active") return counts.queued + counts.running;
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
      const cwd = task.cwd.replace(/\/+$/, "") || "/";
      target = outside.get(cwd);
      if (!target) outside.set(cwd, (target = group(`cwd:${cwd}`, cwd)));
    }
    if (shown.has(task)) target.tasks.push(task);
    if (!isTerminal(task.status)) target.activeTasks++;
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

const SESSION_FILTERS = ["all", "claude_code", "codex", "omp"] as const;
// Etiquetas nunca têm espaço (`normalizeLabel`), então este valor não colide com nenhuma.
const ALL_LABELS = "all labels";

export function ProjectSidebar({
  disabled,
  indicator = "count",
  sessionActivity = "recent",
}: {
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
      <div className="space-y-2 border-b border-line p-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{t("sidebar.projects")}</h2>
          <div className="flex items-center gap-1">
            {!noProjects && (
              <Button
                aria-label={t("sidebar.refreshSessions")}
                title={t("sidebar.refreshSessions")}
                onClick={() => sessions.refetch()}
                disabled={sessions.isFetching}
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
          className="w-full"
        >
          <SegmentedControlIndicator />
          {FILTERS.map((f) => (
            <SegmentedControlItem key={f} value={f} className="flex-1 gap-1.5">
              {t(`sidebar.taskFilter.${f}`)}
              <span aria-hidden className="text-muted-fg tabular-nums">
                {/* As contagens do daemon não conhecem fixadas e etiquetas: com eles, conta o que já veio. */}
                {(pinnedOnly || label ? undefined : filterCount(counts.data, f)) ?? applyFilter(countable, f, extra).length}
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
            initiallyOpen={group === (selected ?? list[0])}
            selection={group === selected ? (params.taskId ?? `${params.agent}:${params.sessionId}`) : undefined}
          />
        ))}
        {tasks.hasNextPage && (
          <Button
            onClick={() => void tasks.fetchNextPage()}
            disabled={tasks.isFetchingNextPage}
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
  initiallyOpen,
  selection,
}: {
  group: Group;
  filtered: boolean;
  indicator: ActivityIndicator;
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
  const [confirmRemove, setConfirmRemove] = useState(false);
  const addProject = useAddProject();
  const navigate = useNavigate();

  const onAction = (value: unknown) => {
    if (value === "overview" && project) {
      void navigate({ to: "/projects/$projectId", params: { projectId: project.id } });
    } else if (value === "copy-path") {
      navigator.clipboard.writeText(cwd).then(
        () => toast.success(t("sidebar.pathCopied")),
        (e: Error) => toast.error(t("sidebar.copyError"), { description: e.message }),
      );
    } else if (value === "add") {
      addProject.mutateAsync(cwd).catch((e: Error) =>
        toast.error(t("projects.addError"), { description: e.message }),
      );
    } else if (value === "remove") {
      setConfirmRemove(true);
    }
  };

  return (
    <Collapsible open={open} onOpenChange={setOpen} className="border-line rounded-lg border">
      <Menu onAction={onAction}>
        <MenuContextTrigger className="group/header flex items-center gap-1 pr-1">
          <CollapsibleTrigger aria-label={t("sidebar.project", { name })} title={cwd} className="group min-w-0 flex-1 gap-2 px-2 py-2 text-left">
            <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
            <FolderIcon aria-hidden className={cx("size-4 shrink-0", project ? "text-muted-fg" : "text-muted-fg/50")} />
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
        </MenuContextTrigger>
        <MenuContent className="min-w-44">
          {project && (
            <MenuItem value="overview">
              <LayoutDashboardIcon aria-hidden className="size-3.5" />
              {t("sidebar.projectOverview")}
            </MenuItem>
          )}
          <MenuItem value="copy-path">
            <CopyIcon aria-hidden className="size-3.5" />
            {t("sidebar.copyPath")}
          </MenuItem>
          {project ? (
            <>
              <MenuSeparator />
              <MenuItem value="remove" className="text-failed">
                <FolderXIcon aria-hidden className="size-3.5" />
                {t("sidebar.removeProject")}
              </MenuItem>
            </>
          ) : (
            <MenuItem value="add" disabled={addProject.isPending}>
              <FolderPlusIcon aria-hidden className="size-3.5" />
              {t("sidebar.addAsProject")}
            </MenuItem>
          )}
        </MenuContent>
      </Menu>
      {project && <RemoveProjectDialog project={project} open={confirmRemove} onOpenChange={setConfirmRemove} />}
      {/* O padding fica dentro: na caixa animada, ele seria o piso da altura e o cartão daria um pulo no fim. */}
      <CollapsiblePanel>
        <div className="space-y-2 px-2 pb-2">
          <GroupItems group={group} filtered={filtered} label={project ? name : cwd} />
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

/** Shows the first items of a long list, growing on demand, and always keeps the selected item visible. */
function useLimited<T>(items: T[], selectedIndex: number) {
  const [limit, setLimit] = useState(SIDEBAR_PAGE);
  const shown = Math.min(items.length, Math.max(limit, selectedIndex + 1));
  return {
    visible: items.slice(0, shown),
    remaining: items.length - shown,
    more: () => setLimit(shown + SIDEBAR_PAGE * 2),
    less: shown > SIDEBAR_PAGE ? () => setLimit(SIDEBAR_PAGE) : undefined,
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

function GroupItems({ group, filtered, label }: { group: Group; filtered: boolean; label: string }) {
  const { project } = group;
  return (
    <>
      <TaskItems tasks={group.tasks} filtered={filtered} label={label} stateKey={`${group.key}:tasks`} />
      {project && <BacklogItems project={project} label={label} stateKey={`${group.key}:backlog`} />}
      {project && <SessionItems sessions={group.sessions} label={label} stateKey={`${group.key}:sessions`} />}
    </>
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
        to="/projects/$projectId/backlog"
        params={{ projectId: project.id }}
        search={(s) => s}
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
  const now = useNow();
  const flip = useFlip<HTMLDivElement>({ enter: false });
  const expanded = useSidebarState((s) => s.subtasks);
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
              const items = [<TaskOption key={task.id} task={task} now={now} />];
              if (subtasks.length > 0) {
                items.push(<SubtasksToggle key={`${SUBTASKS_PREFIX}${task.id}`} parent={task} subtasks={subtasks} open={open} />);
                if (open) items.push(...subtasks.map((sub) => <TaskOption key={sub.id} task={sub} now={now} nested />));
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
  const name = t(open ? "sidebar.hideSubtasks" : "sidebar.showSubtasks", { count: subtasks.length, status: state });
  return (
    <ListboxItem
      value={`${SUBTASKS_PREFIX}${parent.id}`}
      label={name}
      aria-label={name}
      data-open={open ? "" : undefined}
      data-subtasks-toggle=""
      data-flip-id={`${SUBTASKS_PREFIX}${parent.id}`}
      className="text-muted-fg data-highlighted:bg-muted hover:text-fg -mt-1 ms-4 flex items-center gap-1.5 rounded-lg px-2 py-0.5 text-left text-xs"
    >
      <ChevronRightIcon aria-hidden className={cx("size-3 shrink-0", open && "rotate-90")} />
      <CornerDownRightIcon aria-hidden className="size-3 shrink-0" />
      <span aria-hidden className="tabular-nums">{count(subtasks.length)}</span>
      <StatusDot status={status} title={state} />
      <span aria-hidden className="truncate">{t("sidebar.subtaskCount", { count: subtasks.length })}</span>
    </ListboxItem>
  );
}

function TaskOption({ task: t, now, nested = false }: { task: Task; now: number; nested?: boolean }) {
  const { t: translate } = useTranslation();
  return (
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
      <span className="flex items-start gap-2">
        <StatusDot status={t.status} title={translate(`task.status.${t.status}`)} className="mt-1.5" />
        <span className="sr-only">{translate(`task.status.${t.status}`)}: </span>
        <span className="line-clamp-2 min-w-0 flex-1 text-sm leading-snug font-medium">
          {t.pinned && (
            <>
              <PinIcon aria-hidden className="text-primary me-1 inline size-3 align-[-1px]" />
              <span className="sr-only">{translate("sidebar.pinned")} </span>
            </>
          )}
          {t.title ? taskName(t) : t.prompt}
        </span>
      </span>{" "}
      <LabelList labels={t.labels} />{" "}
      {t.status === "failed" && t.failure && (
        <span className="text-failed ps-4 text-xs">{translate(`failure.${t.failure}.title`)} </span>
      )}
      <span className="text-muted-fg flex min-w-0 items-center gap-2 ps-4 text-xs">
        <span className="shrink-0">{AGENT_LABEL[t.agent]}</span>{" "}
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
          {isTerminal(t.status) ? relative(t.created_at, now) : duration(t, now)}
        </span>
      </span>
    </ListboxItem>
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

function SessionItems({ sessions: all, label, stateKey }: { sessions: LocalSession[]; label: string; stateKey: string }) {
  const { t: translate } = useTranslation();
  const flip = useFlip<HTMLDivElement>();
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const now = useNow();
  const maxAge = Number(useUserSettings().sessionMaxAge);
  const keep = params.agent && params.sessionId ? { agent: params.agent, id: params.sessionId } : undefined;
  const { visible: sessions, hidden } = recentSessions(all, maxAge, now, keep);
  const selected = sessions.findIndex((s) => s.id === params.sessionId && s.agent === params.agent);
  const page = useLimited(sessions, selected);
  const stats = useSessionStatsMap().data;

  return (
    <Section title={translate("sidebar.sessionCount", { count: sessions.length })} stateKey={stateKey} reveal={selected >= 0}>
            {sessions.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate("sidebar.noSessions")}</p> : (
              <Listbox
                ref={flip}
                aria-label={translate("sidebar.projectSessions", { name: label })}
                className="task-list"
                value={params.agent && params.sessionId ? `${params.agent}:${params.sessionId}` : null}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  const session = sessions.find((s) => `${s.agent}:${s.id}` === value);
                  if (session) navigate({
                    to: "/sessions/$agent/$sessionId",
                    params: { agent: session.agent, sessionId: session.id },
                    search: (s) => s,
                  });
                }}
              >
                {page.visible.map((session) => {
                  const title = session.title || translate("sidebar.untitledSession");
                  const date = new Date(session.updated_at_ms).toISOString();
                  return (
                    <ListboxItem
                      key={`${session.agent}:${session.id}`}
                      value={`${session.agent}:${session.id}`}
                      data-flip-id={`${session.agent}:${session.id}`}
                      label={title}
                      className="border-line flex flex-col gap-1 rounded-lg border px-3 py-2 text-left data-highlighted:bg-muted data-selected:border-primary"
                    >
                      <span className="line-clamp-2 text-sm font-medium">{title}</span>
                      <span className="text-muted-fg flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
                        <AgentChip agent={session.agent} />
                        {session.archived && <span>{translate("sidebar.archivedSession")}</span>}
                        {session.task_id && <TaskSessionBadge taskId={session.task_id} />}
                        <SessionCost stats={stats?.get(sessionKey(session.agent, session.id))} />
                        <time className="ml-auto shrink-0" dateTime={date}>{relative(date, now)}</time>
                      </span>
                    </ListboxItem>
                  );
                })}
              </Listbox>
            )}
            <ShowMore {...page} />
        {hidden > 0 && <p className="text-muted-fg px-1 text-xs">{translate("sidebar.oldSessionsHidden", { count: hidden, days: maxAge })}</p>}
    </Section>
  );
}
