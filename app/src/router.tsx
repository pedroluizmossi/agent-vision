import { Suspense, lazy, useEffect, useLayoutEffect, useRef, useState, type ComponentType, type JSX } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  Link,
  Outlet,
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  type RouterHistory,
  useNavigate,
  useRouterState,
} from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { BotIcon, ChartColumnIcon, RadioIcon, FolderPlusIcon, HouseIcon, PanelBottomIcon, PanelLeftCloseIcon, PanelLeftOpenIcon, SquareKanbanIcon, SquareTerminalIcon } from "lucide-react";
import { Resizable, ResizableHandle, ResizablePanel, createResizableController } from "@ui-sdk/react/resizable";
import { DAEMON_ADDR } from "@/api";
import { CommandPalette } from "@/components/CommandPalette";
import { Dashboard } from "@/components/Dashboard";
import { DelegateDialog } from "@/components/DelegateDialog";
import { PresetsDialog } from "@/components/PresetsDialog";
import { HelpBot } from "@/components/HelpBot";
import { ProjectSidebar } from "@/components/ProjectSidebar";
import { SettingsDialog } from "@/components/SettingsDialog";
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
import { compareIds } from "@/lib/compare";
import { useCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { costToday } from "@/lib/cost-today";
import { money } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import i18n, { applyLanguage } from "@/lib/i18n";
import { UserSettingsContext } from "@/lib/settings-context";
import { applyAppearance, loadUserSettings, saveUserSettings, type UserSettings } from "@/lib/user-settings";
import { getSidebarState, setLastLocation } from "@/lib/sidebar-state";
import { tableFiltersFromSearch, tableSearchFromFilters, validateRootSearch, validateTaskTableSearch } from "@/router-search";
import { useDocumentTitle } from "@/hooks/use-document-title";
import { useMediaQuery } from "@/hooks/use-media-query";
import { TaskWorkspaceProvider } from "@/lib/task-workspace";
import { layoutStorage } from "@/lib/layout";
import { panel, usePanel } from "@/lib/bottom-panel";

// Telas secundárias carregam sob demanda: ficam fora do pedaço principal do bundle.
// O painel puxa o xterm (terminais): só carrega quando abre.
const BottomPanel = lazy(() => import("@/components/BottomPanel").then((m) => ({ default: m.BottomPanel })));
const Board = lazyScreen(() => import("@/components/Board").then((m) => m.Board));
const SearchView = lazyScreen(() => import("@/components/SearchView").then((m) => m.SearchView));
const CompareView = lazyScreen(() => import("@/components/CompareView").then((m) => m.CompareView));
const LiveWall = lazyScreen(() => import("@/components/LiveWall").then((m) => m.LiveWall));
const TaskTable = lazyScreen(() => import("@/components/TaskTable").then((m) => m.TaskTable));
const ProjectView = lazyScreen(() => import("@/components/ProjectView").then((m) => m.ProjectView));
const SessionView = lazyScreen(() => import("@/components/SessionView").then((m) => m.SessionView));
const UsageView = lazyScreen(() => import("@/components/UsageView").then((m) => m.UsageView));
const TerminalPage = lazyScreen(() => import("@/components/TerminalView").then((m) => m.TerminalPage));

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

const SIDEBAR_PANEL = "sidebar";

function AppShell() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState(loadUserSettings);
  const [preview, setPreview] = useState<UserSettings | null>(null);
  const appearance = preview ?? settings;
  useLayoutEffect(() => applyAppearance(document.documentElement, appearance), [appearance]);
  useLayoutEffect(() => {
    const update = () => applyLanguage(settings.language);
    update();
    if (settings.language !== "system") return;
    window.addEventListener("languagechange", update);
    return () => window.removeEventListener("languagechange", update);
  }, [settings.language]);
  useRestoreLastLocation();
  useDocumentTitle(settings.titleCounts, settings.countSubtasks);
  useSummaryReminder(settings);
  const connection = useDaemonSync();
  const { data: counts } = useTaskCounts(settings.countSubtasks);
  const wide = useMediaQuery("(min-width: 720px)");
  const [shell] = useState(createResizableController);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  // O layout salvo só é lido quando o grupo monta; acompanha o estado da lateral depois disso.
  useEffect(() => setSidebarCollapsed(shell.isCollapsed(SIDEBAR_PANEL)), [shell, wide]);
  const toggleSidebar = () => {
    if (shell.isCollapsed(SIDEBAR_PANEL)) shell.expand(SIDEBAR_PANEL);
    else shell.collapse(SIDEBAR_PANEL);
    setSidebarCollapsed(shell.isCollapsed(SIDEBAR_PANEL));
  };
  useCommand("toggle-sidebar", toggleSidebar);
  const panelState = usePanel();
  const fullscreen = panelState.open && panelState.maximized;
  const docked = panelState.open && !panelState.maximized;
  useCommand("toggle-panel", panel.toggle);
  useCommand("new-chat", panel.newChat);
  // Ctrl+J (⌘J no Mac) abre e fecha o painel, até com o foco num campo ou no terminal.
  // Desligar os atalhos nas preferências desliga este também.
  useEffect(() => {
    if (!settings.keyboardShortcuts) return;
    const listener = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== "j") return;
      event.preventDefault();
      panel.toggle();
    };
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, [settings.keyboardShortcuts]);
  const completed = counts?.completed ?? 0;
  const failed = counts?.failed ?? 0;

  return (
    <div className="flex h-dvh flex-col overflow-clip">
      {/* Uma linha só a partir de 1280px. Os rótulos de menor prioridade voltam conforme a largura
          sobra: o nome em 1440px, a busca em 2xl e o resto em 1800px. */}
      <header className="border-line flex flex-wrap items-center gap-x-3 gap-y-2 border-b px-4 py-2.5 xl:flex-nowrap min-[1800px]:gap-x-6">
        <Button
          aria-label={t(sidebarCollapsed ? "layout.showSidebar" : "layout.hideSidebar")}
          title={t(sidebarCollapsed ? "layout.showSidebar" : "layout.hideSidebar")}
          aria-pressed={!sidebarCollapsed}
          onClick={toggleSidebar}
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
        <nav aria-label={t("nav.main")} className="flex shrink-0 items-center gap-0.5 min-[1800px]:gap-1">
          <Button
            render={<Link to="/" search={(s) => s} activeOptions={{ exact: true, includeSearch: false }} />}
            className={NAV_LINK}
          >
            <HouseIcon aria-hidden /> {t("nav.home")}
          </Button>
          <Button render={<Link to="/board" search={(s) => s} />} className={NAV_LINK}>
            <SquareKanbanIcon aria-hidden /> {t("nav.board")}
          </Button>
          <Button render={<Link to="/live" search={(s) => s} />} className={NAV_LINK}>
            <RadioIcon aria-hidden /> {t("nav.live")}
          </Button>
          <Button render={<Link to="/usage" search={(s) => s} />} className={NAV_LINK}>
            <ChartColumnIcon aria-hidden /> {t("nav.usage")}
          </Button>
        </nav>
        <div className="text-muted-fg hidden min-w-0 items-center gap-3 overflow-hidden text-sm whitespace-nowrap sm:flex min-[1800px]:gap-4">
          <Stat value={counts?.running ?? 0} label={t("router.running")} className="text-running" />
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
            onClick={panel.toggle}
            className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none aria-pressed:text-fg"
          >
            <PanelBottomIcon aria-hidden />
          </Button>
          <DndButton />
          <CommandPalette keyboardShortcuts={settings.keyboardShortcuts} />
          <SettingsDialog settings={settings} onPreview={setPreview} onSave={(next) => {
            saveUserSettings(next);
            setSettings(next);
          }} />
          <PresetsDialog disabled={connection !== "online"} defaults={settings} />
          <DelegateDialog disabled={connection !== "online"} defaults={settings} />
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
        <UserSettingsContext value={appearance}>
        <TaskWorkspaceProvider>
          {/* Larga: lateral à esquerda; estreita: lateral em cima. Cada uma guarda o próprio tamanho. */}
          <Resizable
            key={wide ? "wide" : "narrow"}
            orientation={wide ? "horizontal" : "vertical"}
            autoSaveId={wide ? "shell" : "shell-narrow"}
            storage={layoutStorage}
            controller={shell}
            onLayoutCommit={() => setSidebarCollapsed(shell.isCollapsed(SIDEBAR_PANEL))}
            className="min-h-0 flex-1 rounded-none border-0"
          >
            <ResizablePanel
              id={SIDEBAR_PANEL}
              defaultSize={wide ? "280px" : 40}
              minSize={wide ? "200px" : 15}
              maxSize={wide ? "50%" : 75}
              collapsible
              className="grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0"
            >
              <ProjectSidebar
                disabled={connection !== "online"}
                indicator={appearance.activityIndicator}
                sessionActivity={appearance.sessionActivity}
              />
            </ResizablePanel>
            <ResizableHandle aria-label={t("layout.resizeSidebar")} title={t("layout.resizeSidebarHint")} />
            <ResizablePanel
              id="content"
              minSize={wide ? "320px" : 25}
              className="grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0"
            >
              {docked ? (
                <Resizable orientation="vertical" autoSaveId="bottom-panel" storage={layoutStorage} className="min-h-0 rounded-none border-0">
                  <ResizablePanel id="main" minSize={20} className="grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0">
                    <Outlet />
                  </ResizablePanel>
                  <ResizableHandle aria-label={t("panel.resize")} />
                  <ResizablePanel id="panel" defaultSize={35} minSize={12} className="min-h-0 min-w-0 p-0">
                    <Suspense fallback={null}>
                      <BottomPanel />
                    </Suspense>
                  </ResizablePanel>
                </Resizable>
              ) : fullscreen ? (
                <>
                  {/* Em tela cheia o painel toma o lugar da tela atual, que continua montada e escondida. */}
                  <div hidden inert className="hidden">
                    <Outlet />
                  </div>
                  <Suspense fallback={null}>
                    <BottomPanel />
                  </Suspense>
                </>
              ) : (
                <Outlet />
              )}
            </ResizablePanel>
          </Resizable>
          <HelpBot />
        </TaskWorkspaceProvider>
        </UserSettingsContext>
      </main>
    </div>
  );
}

const NAV_LINK =
  "text-muted-fg no-underline aria-[current=page]:bg-muted aria-[current=page]:text-fg border-transparent bg-transparent shadow-none";

/** Gasto do dia a partir das tarefas já carregadas; some enquanto nenhuma de hoje tem custo. */
function CostToday() {
  const { t } = useTranslation();
  const tasks = useTasks().data;
  // A virada do dia não precisa de precisão de segundos.
  const now = useNow(60_000);
  const total = costToday(tasks ?? [], now);
  if (total == null) return null;
  return (
    <span title={t("router.costTodayTitle")} className="tabular-nums">
      {t("router.costToday", { cost: money(total) })}
    </span>
  );
}

function Stat({ value, label, className }: { value: number; label: string; className: string }) {
  return (
    <span>
      <strong className={cx("font-semibold tabular-nums", className)}>
        {value.toLocaleString(i18n.resolvedLanguage)}
      </strong>{" "}{label}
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
  const agents = useAgents().data ?? [];
  if (projects.isPending) return null;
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
          <Onboarding agents={agents} projects={[]} tasks={[]} />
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

const boardRoute = createRoute({ getParentRoute: () => rootRoute, path: "/board", component: () => <Board /> });

const projectBoardRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/board/$projectId",
  component: () => {
    const { projectId } = projectBoardRoute.useParams();
    return <Board projectId={projectId} />;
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

const routeTree = rootRoute.addChildren([
  indexRoute,
  taskRoute,
  boardRoute,
  projectBoardRoute,
  usageRoute,
  searchRoute,
  compareRoute,
  liveRoute,
  tableRoute,
  projectRoute,
  sessionsRoute,
  sessionRoute,
  terminalRoute,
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
