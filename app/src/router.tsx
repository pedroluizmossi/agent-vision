import { runAction } from "@/lib/actions";
import { useDialogAction, configureShortcuts, setActionRoute, useShortcutDispatcher } from "@/lib/actions";
import { Suspense, lazy, useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentType, type JSX } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  Link,
  Outlet,
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  redirect,
  type RouterHistory,
  useNavigate,
  useParams,
  useRouterState,
} from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { BotIcon, BotMessageSquareIcon, CalendarClockIcon, ChartColumnIcon, RadioIcon, FolderPlusIcon, HouseIcon, MessageSquareIcon, PanelBottomIcon, PanelLeftCloseIcon, PanelLeftOpenIcon, SquareKanbanIcon, SquareTerminalIcon } from "lucide-react";
import { DAEMON_ADDR, ongoingCount } from "@/api";
import { PluginActionHost } from "@/components/PluginActions";
import { TaskActionHost } from "@/components/TaskActionHost";
import { SessionActionHost } from "@/components/SessionActionHost";
import { ProjectActionHost } from "@/components/ProjectActionHost";
import { ScheduleActionHost } from "@/components/ScheduleActionHost";
import { BotActionHost } from "@/components/BotActionHost";
import { PlannedWorkActionHost } from "@/components/PlannedWorkActionHost";
import { WorkItemActionHost } from "@/components/WorkItemActionHost";
import { LinkActionHost } from "@/components/LinkActionHost";
import { ConnectionActionHost } from "@/components/ConnectionActionHost";
import { SkillActionHost } from "@/components/SkillActionHost";
import { PluginAdminActionHost } from "@/components/PluginAdminActionHost";
import { ApiTokenActionHost } from "@/components/ApiTokenActionHost";
import { ServiceActionHost } from "@/components/ServiceActionHost";
import { PresetActionHost } from "@/components/PresetActionHost";
import { DocbotActionHost } from "@/components/DocbotActionHost";
import { CliLinkActionHost } from "@/components/CliLinkActionHost";
import { JobActionHost } from "@/components/JobActionHost";
import { CommandPalette } from "@/components/CommandPalette";
import { Dashboard } from "@/components/Dashboard";
import { DelegateDialog } from "@/components/DelegateDialog";
import { AnalyzePullDialog } from "@/components/docbot/AnalyzePullDialog";
import { BotDialogs } from "@/components/bots/BotDialogs";
import { PluginStripes, usePluginWindows } from "@/components/PluginWindows";
import { ProjectSidebar } from "@/components/ProjectSidebar";
import { SettingsDialog } from "@/components/settings/SettingsDialog";
import { ActivityButton } from "@/components/ActivityButton";
import { DndButton } from "@/components/DndButton";
import { Onboarding } from "@/components/Onboarding";
import { useSummaryReminder } from "@/lib/summary-reminder";
import { TaskView } from "@/components/TaskView";
import {
  useDaemonSync,
  useAgents,
  useProjects,
  useTask,
  useTaskCounts,
  useTaskEvents,
  useTasks,
  type Connection,
} from "@/lib/daemon";
import { SetupDialog } from "@/components/setup/SetupDialog";
import { compareIds } from "@/lib/compare";
import "@/lib/app-actions";
import { cx } from "@/lib/cx";
import { useCostToday } from "@/lib/cost-today";
import { money } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import i18n, { applyLanguage } from "@/lib/i18n";
import { setItemTitles } from "@/lib/task-name";
import { UpdateUserSettingsContext, UserSettingsContext } from "@/lib/settings-context";
import { applyAppearance, loadUserSettings, saveUserSettings, type UserSettings } from "@/lib/user-settings";
import { getSidebarState, setLastLocation } from "@/lib/sidebar-state";
import { tableFiltersFromSearch, tableSearchFromFilters, validateRootSearch, validateTaskTableSearch } from "@/router-search";
import { validateBoardSearch } from "@/lib/board-view-search";
import { BOT_TABS, type BotTab } from "@/lib/bots";
import { useDocumentTitle } from "@/hooks/use-document-title";
import { TaskWorkspaceProvider } from "@/lib/task-workspace";
import { CloseGuard } from "@/components/CloseGuard";
import { panel, usePanel } from "@/lib/bottom-panel";
import { isVisible, toolWindows, useLayout } from "@/lib/tool-windows";
import { Workbench } from "@/components/workbench/Workbench";

// Telas secundárias carregam sob demanda: ficam fora do pedaço principal do bundle.
// O painel puxa o xterm (terminais): só carrega quando abre.
const BottomPanel = lazy(() => import("@/components/BottomPanel").then((m) => ({ default: m.BottomPanel })));
// A janela Serviços também puxa o xterm (o log de cada serviço).
const ServicesPanel = lazy(() => import("@/components/ServicesPanel").then((m) => ({ default: m.ServicesPanel })));
// O painel de ajuda puxa o chat (transcript, markdown); só carrega quando abre.
const ActivityPanel = lazy(() => import("@/components/ActivityPanel").then((m) => ({ default: m.ActivityPanel })));
const ReviewPanel = lazy(() => import("@/components/ReviewPanel").then((m) => ({ default: m.ReviewPanel })));
const WorkItemsPanel = lazy(() => import("@/components/WorkItemsPanel").then((m) => ({ default: m.WorkItemsPanel })));
const HelpPanel = lazy(() => import("@/components/HelpPanel").then((m) => ({ default: m.HelpPanel })));
const Board = lazyScreen(() => import("@/components/Board").then((m) => m.Board));
const SearchView = lazyScreen(() => import("@/components/SearchView").then((m) => m.SearchView));
const CompareView = lazyScreen(() => import("@/components/CompareView").then((m) => m.CompareView));
const LiveWall = lazyScreen(() => import("@/components/LiveWall").then((m) => m.LiveWall));
const TaskTable = lazyScreen(() => import("@/components/TaskTable").then((m) => m.TaskTable));
const ProjectView = lazyScreen(() => import("@/components/ProjectView").then((m) => m.ProjectView));
const ProjectConversation = lazyScreen(() => import("@/components/ProjectConversation").then((m) => m.ProjectConversation));
const SessionView = lazyScreen(() => import("@/components/SessionView").then((m) => m.SessionView));
const UsageView = lazyScreen(() => import("@/components/UsageView").then((m) => m.UsageView));
const NewChatScreen = lazyScreen(() => import("@/components/ChatScreen").then((m) => m.NewChatScreen));
const ChatScreen = lazyScreen(() => import("@/components/ChatScreen").then((m) => m.ChatScreen));
const TerminalPage = lazyScreen(() => import("@/components/TerminalView").then((m) => m.TerminalPage));
const BotsScreen = lazyScreen(() => import("@/components/bots/BotsScreen").then((m) => m.BotsScreen));
const BotScreen = lazyScreen(() => import("@/components/bots/BotScreen").then((m) => m.BotScreen));
const LinksScreen = lazyScreen(() => import("@/components/bots/LinksScreen").then((m) => m.LinksScreen));
const AgentsScreen = lazyScreen(() => import("@/components/bots/AgentsScreen").then((m) => m.AgentsScreen));
const SchedulesScreen = lazyScreen(() => import("@/components/bots/SchedulesScreen").then((m) => m.SchedulesScreen));

function lazyScreen<P extends object>(load: () => Promise<ComponentType<P>>) {
  const Lazy = lazy(() => load().then((component) => ({ default: component })));
  return function Screen(props: P) {
    return (
      <Suspense fallback={<ScreenLoading />}>
        <Lazy {...(props as P & JSX.IntrinsicAttributes)} />
      </Suspense>
    );
  };
}

function ScreenLoading() {
  const { t } = useTranslation();
  return <p role="status" className="text-muted-fg p-8 text-sm">{t("router.loadingScreen")}</p>;
}

function AppShell() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState(loadUserSettings);
  // Funcional: duas mudanças no mesmo instante (um controle que grava dois campos) não se perdem.
  const updateSettings = useCallback((patch: Partial<UserSettings>) => {
    setSettings((current) => {
      const next = { ...current, ...patch };
      saveUserSettings(next);
      return next;
    });
  }, []);
  useLayoutEffect(() => applyAppearance(document.documentElement, settings), [settings]);
  useLayoutEffect(() => {
    const update = () => applyLanguage(settings.language);
    update();
    if (settings.language !== "system") return;
    window.addEventListener("languagechange", update);
    return () => window.removeEventListener("languagechange", update);
  }, [settings.language]);
  useRestoreLastLocation();
  setItemTitles(settings.taskItemTitle);
  useDocumentTitle(settings.titleCounts, settings.countSubtasks);
  useSummaryReminder(settings);
  const connection = useDaemonSync();
  const { data: counts } = useTaskCounts(settings.countSubtasks);
  const layout = useLayout();
  const pluginWindows = usePluginWindows();
  const sidebarCollapsed = !isVisible(layout, "projects");
  const panelState = usePanel();
  const fullscreen = panelState.open && panelState.maximized;
  const docked = panelState.open && !panelState.maximized;
  useActionRouting();
  useLayoutEffect(
    () => configureShortcuts({ keymap: settings.keymap, enabled: settings.keyboardShortcuts }),
    [settings.keymap, settings.keyboardShortcuts],
  );
  useShortcutDispatcher();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const botsArea = pathname === "/links" || pathname === "/agents";
  const navigate = useNavigate();
  // Os agents viraram uma tela da área de bots: a ação da paleta e os atalhos levam até ela.
  useDialogAction("tasks.presets", () => void navigate({ to: "/agents", search: (s) => validateRootSearch(s) }));
  const completed = (counts?.completed ?? 0) + (counts?.review ?? 0);
  const failed = counts?.failed ?? 0;
  const ongoingHint = (["waiting", "blocked"] as const)
    .filter((status) => counts?.[status])
    .map((status) => t(`task.tree.count.${status}`, { count: counts?.[status] }))
    .join(" · ");

  return (
    <div className="relative flex h-dvh flex-col overflow-clip">
      {/* As ações adicionais podem quebrar linha. Os rótulos voltam conforme a largura
          sobra: o nome em 1440px, os contadores em 1510px, a busca em 2xl e o resto em 1800px. */}
      <header className="app-header border-line flex flex-wrap items-center gap-x-3 gap-y-2 border-b px-4 py-2.5 xl:flex-nowrap min-[1800px]:gap-x-6">
        <Button
          aria-label={t(sidebarCollapsed ? "layout.showSidebar" : "layout.hideSidebar")}
          title={t(sidebarCollapsed ? "layout.showSidebar" : "layout.hideSidebar")}
          aria-pressed={!sidebarCollapsed}
          onClick={() => runAction("view.toggleSidebar", undefined, "button")}
          className="text-muted-fg -ml-1 border-transparent bg-transparent px-1.5 shadow-none"
        >
          {sidebarCollapsed ? <PanelLeftOpenIcon aria-hidden /> : <PanelLeftCloseIcon aria-hidden />}
        </Button>
        <div className="flex shrink-0 items-center gap-2 font-semibold tracking-tight whitespace-nowrap">
          <span className="bg-primary/15 text-primary grid size-7 place-items-center rounded-lg">
            <BotIcon aria-hidden className="size-4" />
          </span>
          <span className="xl:max-[1440px]:sr-only">agent-vision</span>
        </div>
        <nav aria-label={t("nav.main")} className="flex min-w-0 max-w-full flex-wrap items-center gap-0.5 min-[1800px]:gap-1">
          <Button
            render={<Link to="/" search={(s) => validateRootSearch(s)} activeOptions={{ exact: true, includeSearch: false }} />}
            className={NAV_LINK}
          >
            <HouseIcon aria-hidden /> {t("nav.home")}
          </Button>
          <Button render={<Link to="/chat" search={(s) => validateRootSearch(s)} />} className={NAV_LINK}>
            <MessageSquareIcon aria-hidden /> {t("nav.chat")}
          </Button>
          <Button render={<Link to="/board" search={(s) => validateRootSearch(s)} />} className={NAV_LINK}>
            <SquareKanbanIcon aria-hidden /> {t("nav.board")}
          </Button>
          <Button render={<Link to="/live" search={(s) => validateRootSearch(s)} />} className={NAV_LINK}>
            <RadioIcon aria-hidden /> {t("nav.live")}
          </Button>
          {/* Agents e Vínculos são parte da área dos bots: o botão fica marcado nelas também. */}
          <Button
            render={<Link to="/bots" search={(s) => validateRootSearch(s)} />}
            className={cx(NAV_LINK, botsArea && "bg-muted text-fg")}
          >
            <BotMessageSquareIcon aria-hidden /> {t("nav.bots")}
          </Button>
          <Button render={<Link to="/schedules" search={(s) => validateRootSearch(s)} />} className={NAV_LINK}>
            <CalendarClockIcon aria-hidden /> {t("nav.agenda")}
          </Button>
          <Button render={<Link to="/usage" search={(s) => validateRootSearch(s)} />} className={NAV_LINK}>
            <ChartColumnIcon aria-hidden /> {t("nav.usage")}
          </Button>
          {pluginWindows.navigation.map((a) => <Button key={a.key}
            render={<Link to="/plugins/$pluginId/$screenId" params={{ pluginId: a.plugin, screenId: a.id }} />}
            title={a.title} className={cx(NAV_LINK, "min-w-0 max-w-full")}>
            <a.Icon aria-hidden /> <span className="truncate">{a.label}</span>
          </Button>)}
        </nav>
        <div className="text-muted-fg hidden min-w-0 shrink-0 items-center gap-3 text-sm whitespace-nowrap sm:flex min-[1800px]:gap-4">
          <Stat
            value={ongoingCount(counts)}
            label={t("router.running")}
            className="text-running"
            title={ongoingHint || undefined}
          />
          <Stat value={completed} label={t("router.completed", { count: completed })} className="text-completed" />
          <Stat value={failed} label={t("router.failed", { count: failed })} className="text-failed" />
          {settings.showCostToday && <CostToday />}
        </div>
        <div className="ml-auto flex shrink-0 items-center gap-1.5 min-[1800px]:gap-3">
          <ConnectionIndicator connection={connection} />
          <Button
            aria-label={t("panel.fullscreen")}
            title={t("panel.fullscreenHint")}
            aria-pressed={fullscreen}
            onClick={panel.toggleFullscreen}
            className="text-muted-fg aria-pressed:bg-muted aria-pressed:text-fg gap-1.5 border-transparent bg-transparent px-2 shadow-none"
          >
            <SquareTerminalIcon aria-hidden />
            <span className="hidden text-sm min-[1800px]:inline">{t("panel.consoleLabel")}</span>
          </Button>
          <Button
            aria-label={t("panel.toggle")}
            title={t("panel.toggleHint")}
            aria-pressed={docked}
            onClick={() => runAction("view.togglePanel", undefined, "button")}
            className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none aria-pressed:text-fg"
          >
            <PanelBottomIcon aria-hidden />
          </Button>
          {settings.showActivityButton && <ActivityButton countSubtasks={settings.countSubtasks} />}
          <DndButton />
          <PluginActionHost />
          <CommandPalette />
          <SettingsDialog settings={settings} onChange={updateSettings} />
          <DelegateDialog disabled={connection !== "online"} defaults={settings} />
          <AnalyzePullDialog />
          <BotDialogs />
        </div>
      </header>

      {connection === "offline" && (
        <p role="status" className="bg-failed/10 border-line border-b px-4 py-2 text-sm">
          <Trans
            i18nKey="router.daemonUnavailable"
            values={{ address: DAEMON_ADDR, command: "av daemon" }}
            components={{
              addressCode: <code className="font-mono" />,
              commandCode: <code className="font-mono" />,
            }}
          />
        </p>
      )}

      <main className="flex min-h-0 flex-1">
        <UserSettingsContext value={settings}>
        <UpdateUserSettingsContext value={updateSettings}>
        <TaskWorkspaceProvider>
          <PluginStripes value={pluginWindows.stripes}>
          <Workbench
            available={["projects", "console", "services", "workItems", "activity", "review", ...(settings.helpBot ? ["help"] : []), ...(pluginWindows.panel ? ["plugins"] : [])]}
            stripes={settings.toolWindowStripes}
            contents={{
              projects: (
                <ProjectSidebar
                  pluginLinks={pluginWindows.links}
                  disabled={connection !== "online"}
                  indicator={settings.activityIndicator}
                  sessionActivity={settings.sessionActivity}
                />
              ),
              plugins: pluginWindows.panel,
              console: <Suspense fallback={null}><BottomPanel /></Suspense>,
              services: <Suspense fallback={null}><ServicesPanel /></Suspense>,
              workItems: <Suspense fallback={null}><WorkItemsPanel /></Suspense>,
              activity: <Suspense fallback={null}><ActivityPanel /></Suspense>,
              review: <Suspense fallback={null}><ReviewPanel /></Suspense>,
              help: <Suspense fallback={null}><HelpPanel onClose={() => toolWindows.hide("help")} /></Suspense>,
            }}
          >
            <Outlet />
          </Workbench>
          </PluginStripes>
          <SetupDialog connection={connection} />
          <CloseGuard />
          <TaskActionHost />
          <SessionActionHost />
          <ProjectActionHost />
          <ScheduleActionHost />
          <BotActionHost />
          <PlannedWorkActionHost />
          <WorkItemActionHost />
          <LinkActionHost />
          <ConnectionActionHost />
          <SkillActionHost />
          <PluginAdminActionHost />
          <ApiTokenActionHost />
          <ServiceActionHost />
          <PresetActionHost />
          <DocbotActionHost />
          <CliLinkActionHost />
          <JobActionHost />
        </TaskWorkspaceProvider>
        </UpdateUserSettingsContext>
        </UserSettingsContext>
      </main>
    </div>
  );
}

const NAV_LINK =
  "text-muted-fg no-underline aria-[current=page]:bg-muted aria-[current=page]:text-fg border-transparent bg-transparent shadow-none";

/** Gasto do dia pelo uso agregado do daemon (como a tela Uso); some enquanto nada de hoje tem custo. */
function CostToday() {
  const { t } = useTranslation();
  // A virada do dia não precisa de precisão de segundos.
  const now = useNow(60_000);
  const { total } = useCostToday(now);
  if (total == null) return null;
  return (
    <span title={t("router.costTodayTitle")} className="tabular-nums">
      {t("router.costToday", { cost: money(total) })}
    </span>
  );
}

function Stat({ value, label, className, title }: { value: number; label: string; className: string; title?: string }) {
  return (
    <span title={title ?? label}>
      <strong className={cx("font-semibold tabular-nums", className)}>
        {value.toLocaleString(i18n.resolvedLanguage)}
      </strong><span className="xl:max-[1510px]:sr-only">{" "}{label}</span>
    </span>
  );
}

function ConnectionIndicator({ connection }: { connection: Connection }) {
  const { t } = useTranslation();
  const label = t(`router.${connection}`);
  return (
    <span
      className="text-muted-fg flex shrink-0 items-center gap-1.5 text-xs whitespace-nowrap"
      title={`${label} · ${t("router.daemonAddress", { address: DAEMON_ADDR })}`}
    >
      <span
        aria-hidden
        className={cx(
          "size-2 rounded-pill",
          connection === "online" && "bg-completed",
          connection === "connecting" && "bg-queued animate-pulse",
          connection === "offline" && "bg-failed",
        )}
      />
      {/* Conectado é o normal: sem folga fica só o ponto; os outros estados sempre trazem o texto. */}
      <span className={cx(connection === "online" && "sr-only min-[1800px]:not-sr-only")}>{label}</span>
    </span>
  );
}

function Home() {
  const { t } = useTranslation();
  const projects = useProjects();
  const tasks = useTasks();
  const agents = useAgents().data ?? [];
  if (projects.isPending || tasks.isPending) return null;
  if (projects.data?.length === 0) {
    return (
      <section className="text-muted-fg flex flex-col items-center justify-center gap-2 p-8 text-center">
        <FolderPlusIcon className="size-8" />
        <h1 className="text-fg text-lg font-semibold">{t("router.firstProject")}</h1>
        <p className="max-w-sm text-sm">
          <Trans
            i18nKey="router.firstProjectHelp"
            values={{ add: t("projects.add") }}
            components={{ addAction: <strong /> }}
          />
        </p>
        <div className="mt-4 w-full max-w-lg text-left">
          <Onboarding agents={agents} projects={[]} tasks={tasks.data ?? []} />
        </div>
      </section>
    );
  }
  return <Dashboard />;
}

function TaskPage() {
  const { t } = useTranslation();
  const { taskId } = taskRoute.useParams();
  const task = useTask(taskId);
  const events = useTaskEvents(taskId);
  if (task.isPending || (task.data && events.isPending)) return null;
  if (!task.data) {
    return (
      <section className="text-muted-fg p-8 text-center text-sm">{t("router.taskNotFound")}</section>
    );
  }
  return <TaskView key={taskId} task={task.data} events={events.data ?? []} />;
}

function PageNotFound() {
  const { t } = useTranslation();
  return <p className="text-muted-fg p-8 text-sm">{t("router.pageNotFound")}</p>;
}

function RouteError({ error }: { error: unknown }) {
  const { t } = useTranslation();
  const message = error instanceof Error ? error.message : typeof error === "string" ? error : null;
  return (
    <section className="space-y-2 p-8 text-sm">
      <p role="alert">{t("router.error")}</p>
      {message && (
        <Collapsible defaultOpen={import.meta.env.DEV}>
          <CollapsibleTrigger>{t("router.errorDetails")}</CollapsibleTrigger>
          <CollapsiblePanel>
            <pre className="overflow-auto"><code>{message}</code></pre>
          </CollapsiblePanel>
        </Collapsible>
      )}
    </section>
  );
}

const rootRoute = createRootRoute({ component: AppShell, validateSearch: validateRootSearch });

const indexRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });

const taskRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/tasks/$taskId",
  component: TaskPage,
});

const boardRoute = createRoute({ getParentRoute: () => rootRoute, path: "/board", validateSearch: validateBoardSearch, component: () => <Board /> });

const projectBoardRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/board/$projectId",
  validateSearch: validateBoardSearch,
  component: () => {
    const { projectId } = projectBoardRoute.useParams();
    return <Board projectId={projectId} />;
  },
});

const newChatRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/chat",
  // `project`: o projeto em foco de onde o chat foi aberto; a pasta começa nele.
  validateSearch: (search: Record<string, unknown>): { project?: string } =>
    typeof search.project === "string" && search.project ? { project: search.project } : {},
  component: function NewChatPage() {
    const { project } = newChatRoute.useSearch();
    return <NewChatScreen key={project ?? ""} projectId={project} />;
  },
});

const chatRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/chat/$taskId",
  component: () => {
    const { taskId } = chatRoute.useParams();
    return <ChatScreen key={taskId} taskId={taskId} />;
  },
});

const searchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/search",
  validateSearch: (search: Record<string, unknown>): { q?: string } =>
    typeof search.q === "string" && search.q ? { q: search.q } : {},
  component: function SearchPage() {
    const { q } = searchRoute.useSearch();
    return <SearchView q={q ?? ""} />;
  },
});

const compareRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/compare",
  // `ids=a,b,c` é a forma atual; `a`/`b` continuam valendo para links antigos.
  validateSearch: (search: Record<string, unknown>): { ids?: string; a?: string; b?: string } => ({
    ...(typeof search.ids === "string" && search.ids ? { ids: search.ids } : {}),
    ...(typeof search.a === "string" && search.a ? { a: search.a } : {}),
    ...(typeof search.b === "string" && search.b ? { b: search.b } : {}),
  }),
  component: function ComparePage() {
    const search = compareRoute.useSearch();
    return <CompareView ids={compareIds(search)} />;
  },
});

const projectRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/projects/$projectId",
  component: () => {
    const { projectId } = projectRoute.useParams();
    return <ProjectView key={projectId} projectId={projectId} />;
  },
});

const projectConversationRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/projects/$projectId/conversation",
  component: () => {
    const { projectId } = projectConversationRoute.useParams();
    return <ProjectConversation key={projectId} projectId={projectId} />;
  },
});

const projectBacklogRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/projects/$projectId/backlog",
  // O backlog virou a visão Plano do quadro.
  validateSearch: validateBoardSearch,
  beforeLoad: ({ params, search }) => {
    throw redirect({ to: "/board/$projectId", params, search: { ...search, view: "plan" }, replace: true });
  },
});

const tableRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/tasks",
  validateSearch: validateTaskTableSearch,
  component: function TaskTablePage() {
    const search = tableRoute.useSearch();
    const navigate = tableRoute.useNavigate();
    return (
      <TaskTable
        filters={tableFiltersFromSearch(search)}
        // Digitar na busca substitui a entrada do histórico; os outros filtros criam uma nova.
        onFiltersChange={(next, replace) =>
          void navigate({ search: (s) => ({ ...validateRootSearch(s), ...tableSearchFromFilters(next) }), replace })}
      />
    );
  },
});

const liveRoute = createRoute({ getParentRoute: () => rootRoute, path: "/live", component: () => <LiveWall /> });

const usageRoute = createRoute({ getParentRoute: () => rootRoute, path: "/usage", component: () => <UsageView /> });

const sessionsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions",
  component: function SessionsPage() {
    const { t } = useTranslation();
    return <p className="text-muted-fg p-8 text-sm">{t("router.selectSession")}</p>;
  },
});

const sessionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions/$agent/$sessionId",
  component: () => {
    const { agent, sessionId } = sessionRoute.useParams();
    return <SessionView key={`${agent}:${sessionId}`} agent={agent} sessionId={sessionId} />;
  },
});

const terminalRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/terminals/$terminalId",
  component: () => {
    const { terminalId } = terminalRoute.useParams();
    return <TerminalPage key={terminalId} terminalId={terminalId} />;
  },
});

const PluginScreen = lazyScreen(() => import("@/components/PluginScreen").then((m) => m.PluginScreen));
const pluginRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/plugins/$pluginId/$screenId",
  component: function PluginPage() {
    return <PluginScreen {...pluginRoute.useParams()} />;
  },
});

const botsRoute = createRoute({ getParentRoute: () => rootRoute, path: "/bots", component: () => <BotsScreen /> });

const botRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/bots/$botId",
  // A aba e o pedido aberto ficam na URL; sem aba, um pedido abre em Pedidos de PR e o resto na Visão geral.
  validateSearch: (search: Record<string, unknown>): { tab?: BotTab; request?: string } => ({
    ...(BOT_TABS.some((tab) => tab === search.tab) && search.tab !== "overview" ? { tab: search.tab as BotTab } : {}),
    ...(typeof search.request === "string" && search.request ? { request: search.request } : {}),
  }),
  component: function BotPage() {
    const { botId } = botRoute.useParams();
    const search = botRoute.useSearch();
    const navigate = botRoute.useNavigate();
    return (
      <BotScreen
        key={botId}
        botId={botId}
        tab={search.tab ?? (search.request ? "requests" : "overview")}
        requestId={search.request}
        onNavigate={(next) =>
          void navigate({
            search: (s) => ({
              ...validateRootSearch(s),
              // Um pedido aberto já leva a Pedidos de PR: a aba só entra na URL quando diz outra coisa.
              ...(next.tab && next.tab !== "overview" && !(next.tab === "requests" && next.request) ? { tab: next.tab } : {}),
              ...(next.request ? { request: next.request } : {}),
            }),
          })}
      />
    );
  },
});

const agentsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/agents",
  // O agent aberto fica na URL; `new` é um agent novo, ainda sem id. `preset`, e não `agent`: um link que leve a
  // busca adiante cairia no filtro de CLI da tabela de tarefas.
  validateSearch: (search: Record<string, unknown>): { preset?: string } =>
    typeof search.preset === "string" && search.preset ? { preset: search.preset } : {},
  component: function AgentsPage() {
    const search = agentsRoute.useSearch();
    const navigate = agentsRoute.useNavigate();
    return (
      <AgentsScreen
        agentId={search.preset}
        onSelect={(id) =>
          void navigate({ replace: true, search: (s) => ({ ...validateRootSearch(s), preset: id ?? "new" }) })}
      />
    );
  },
});

const linksRoute = createRoute({ getParentRoute: () => rootRoute, path: "/links", component: () => <LinksScreen /> });

const schedulesRoute = createRoute({ getParentRoute: () => rootRoute, path: "/schedules", component: () => <SchedulesScreen /> });

const routeTree = rootRoute.addChildren([
  indexRoute,
  newChatRoute,
  chatRoute,
  taskRoute,
  boardRoute,
  projectBoardRoute,
  usageRoute,
  searchRoute,
  compareRoute,
  liveRoute,
  tableRoute,
  projectRoute,
  projectConversationRoute,
  projectBacklogRoute,
  sessionsRoute,
  sessionRoute,
  terminalRoute,
  pluginRoute,
  botsRoute,
  botRoute,
  agentsRoute,
  linksRoute,
  schedulesRoute,
]);

export function createAppRouter(history: RouterHistory) {
  return createRouter({
    routeTree,
    history,
    defaultNotFoundComponent: PageNotFound,
    defaultErrorComponent: RouteError,
  });
}

// Hash history: o webview do Tauri serve só o index.html, sem fallback de rotas.
export const router = createAppRouter(createHashHistory());

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

/** As ações recebem a rota atual e como navegar (`lib/actions.ts`). */
function useActionRouting() {
  const navigate = useNavigate();
  const location = useRouterState({ select: (s) => s.location.pathname });
  const params = useParams({ strict: false }) as Record<string, string>;
  setActionRoute({ pathname: location, params, navigate: (to) => void navigate({ to }) });
}

/** Reabre a última tela (tarefa, sessão, filtro) quando o app começa na tela inicial, e acompanha a navegação. */
function useRestoreLastLocation() {
  const navigate = useNavigate();
  const href = useRouterState({ select: (s) => s.location.href });
  const restored = useRef(false);
  useEffect(() => {
    if (!restored.current) {
      restored.current = true;
      const last = getSidebarState().last;
      // Terminais vivem na memória do daemon e podem não existir mais.
      if (href === "/" && last && last !== "/" && !last.startsWith("/terminals/")) {
        void navigate({ href: last, replace: true });
        return;
      }
    }
    setLastLocation(href);
  }, [href, navigate]);
}
