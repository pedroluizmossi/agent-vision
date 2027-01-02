import { useScope } from "@/lib/workspaces";
import { ToolWindowMenu } from "@/components/workbench/ToolWindowMenu";
import { memo, useMemo, useRef, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronRightIcon, FolderPlusIcon, MessageSquarePlusIcon, PinIcon, SlidersHorizontalIcon, RotateCwIcon, TagIcon } from "lucide-react";
import { useNow } from "@/hooks/use-now";
import { useActiveChats, useChats, useChatSubtasks, useLabels, useProjects, useTaskCounts, useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { setSectionCollapsed, setTaskLabel, setTaskPinnedOnly, useSidebarState } from "@/lib/sidebar-state";
import { terminalsQuery } from "@/lib/terminals";
import type { ActivityIndicator, SessionActivity } from "@/lib/user-settings";
import { compactCount, count } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { folderItems, folderTree, type FolderNode } from "@/lib/project-tree";
import { useActiveSessions, useProjectSessions, type LocalSession } from "@/lib/sessions";
import { liveSessions } from "@/lib/sidebar-sessions";
import { useUserSettings } from "@/lib/settings-context";
import { FILTERS, type Filter } from "@/router-search";
import { AddProjectDialog } from "./AddProjectDialog";
import { applyFilter, filterCount, isFiltered } from "./sidebar/filters";
import { type Group, groups, RECENT_SESSION_MS, reuseGroups } from "./sidebar/groups";
import { FolderGroup, ProjectGroup } from "./sidebar/ProjectGroups";
import { HiddenFolders } from "./sidebar/HiddenFolders";
import { RemoteItems, useRemoteCounts } from "./sidebar/RemoteItems";
import { SidebarJobs } from "./sidebar/SidebarJobs";

export { type TaskListFilter, applyFilter, isFiltered, filterCount } from "./sidebar/filters";
export { RECENT_SESSION_MS } from "./sidebar/groups";
export { SIDEBAR_PAGE } from "./sidebar/sidebar-parts";
export { GitSummary } from "./sidebar/ProjectGroups";

// Etiquetas nunca têm espaço (`normalizeLabel`), então este valor não colide com nenhuma.
const ALL_LABELS = "all labels";

/**
 * Trocar de conversa ou de tela não redesenha a barra: ela, os projetos e as linhas são `memo`, e cada parte lê da
 * rota só o que usa (o item dela que está aberto). Uma propriedade nova destes componentes precisa manter a identidade.
 */
export const ProjectSidebar = memo(function ProjectSidebar({
  disabled,
  indicator = "count",
  sessionActivity = "recent",
}: {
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
  const elsewhere = useRemoteCounts(extra);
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
  const hidden = useSidebarState((s) => s.hidden);
  const drawnGroups = useRef<Group[]>([]);
  const [list, hiddenFolders] = useMemo(() => {
    const live = new Set(
      (terminals.data ?? []).filter((term) => term.exit_code == null && term.session_id).map((term) => `${term.agent}:${term.session_id}`),
    );
    const isSessionActive = (s: LocalSession) =>
      live.has(`${s.agent}:${s.id}`) ||
      (sessionActivity === "recent" && !s.archived && now - s.updated_at_ms < RECENT_SESSION_MS);
    const all = drawnGroups.current = reuseGroups(drawnGroups.current, groups(projects.data ?? [], tasks.data ?? [], filter, extra, local, isSessionActive, i18n.resolvedLanguage, settings.countSubtasks,
      settings.countChats ? activeChats : undefined, hidden))
      .filter((group) => inScope(group.project?.id));
    return [all.filter((group) => !group.hiddenBy), [...new Set(all.flatMap((group) => group.hiddenBy ?? []))]];
  }, [projects.data, tasks.data, filter, extra, local, terminals.data, sessionActivity, now, i18n.resolvedLanguage, settings.countSubtasks, settings.countChats, activeChats, inScope, hidden]);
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
  const loading = projects.isPending || tasks.isPending;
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
            const here = (pinnedOnly || label ? undefined : filterCount(counts.data, f, !settings.countSubtasks))
              ?? (f === "yours" ? null : applyFilter(countable, f, extra).length);
            const total = here == null ? null : here + (elsewhere?.[f] ?? 0);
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
        {loading && <ProjectsSkeleton label={t("sidebar.loadingProjects")} />}
        {!loading && sessions.isLoading && <p role="status" className="av-shimmer text-muted-fg p-2 text-xs">{t("sidebar.loadingSessions")}</p>}
        {sessions.isError && <p role="alert" className="text-failed p-2 text-xs">{t("sidebar.sessionsError")}</p>}
        {!!sessions.data?.unreadable && (
          <p role="status" className="text-muted-fg p-2 text-xs">{t("sidebar.unreadableSessions", { count: sessions.data.unreadable })}</p>
        )}
        {list.length === 0 && !noProjects && !loading && !sessions.isLoading && (
          <p className="text-muted-fg p-4 text-center text-sm">{t("sidebar.noMatchingProjects")}</p>
        )}
        {settings.sidebarJobs && <SidebarJobs />}
        {!collapsed && tree && renderLevel(tree)}
        {!collapsed && (tree ? list.filter((group) => !group.project) : list).map(renderGroup)}
        <RemoteItems extra={extra} />
        {!collapsed && <HiddenFolders folders={hiddenFolders} />}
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

/** O lugar dos projetos enquanto o daemon não responde: "nenhum projeto" só com a lista na mão. */
function ProjectsSkeleton({ label }: { label: string }) {
  return (
    <div role="status" aria-label={label} className="flex flex-col gap-3 p-2">
      {["w-1/2", "w-4/5", "w-2/3", "w-1/2", "w-3/4", "w-3/5"].map((width, i) => (
        <span key={i} aria-hidden className={cx("bg-muted h-3.5 rounded-sm motion-safe:animate-pulse", width)} />
      ))}
    </div>
  );
}

/** Até quantos projetos as pastas começam abertas; acima disso, o usuário abre as que usa. */
const OPEN_FOLDERS_UP_TO = 12;
