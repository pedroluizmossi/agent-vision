import { DocsDialog } from "@/components/DocsDialog";
import { runAction } from "@/lib/actions";
import { useDialogAction, configureShortcuts, setActionRoute, useShortcutDispatcher } from "@/lib/actions";
import { Suspense, lazy, useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentType } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  Link,
  Navigate,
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
import { toast } from "@ui-sdk/react/toast";
import { NetworkIcon, BotMessageSquareIcon, CalendarClockIcon, ChartColumnIcon, RadioIcon, FolderPlusIcon, HouseIcon, MessageSquareIcon, PanelLeftCloseIcon, PanelLeftOpenIcon, RotateCwIcon, SquareKanbanIcon, SquareTerminalIcon, StoreIcon, WorkflowIcon } from "lucide-react";
import { DAEMON_ADDR } from "@/api";
import { PluginActionHost } from "@/components/PluginActions";
import { TitleTooltip } from "@/components/TitleTooltip";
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
import { PackageActionHost } from "@/components/store/PackageActionHost";
import { TrialBar } from "@/components/store/TrialBar";
import { PackageArtContext } from "@/lib/package-art";
import { PackageShellContext, usePackageLook, useMovedMascots, usePackageUpdates } from "@/lib/packages";
import { PluginAdminActionHost } from "@/components/PluginAdminActionHost";
import { ApiTokenActionHost } from "@/components/ApiTokenActionHost";
import { ServiceActionHost } from "@/components/ServiceActionHost";
import { PresetActionHost } from "@/components/PresetActionHost";
import { CliLinkActionHost } from "@/components/CliLinkActionHost";
import { JobActionHost } from "@/components/JobActionHost";
import { CommandPalette } from "@/components/CommandPalette";
import { Dashboard } from "@/components/Dashboard";
import { DelegateDialog } from "@/components/DelegateDialog";
import { BotDialogs } from "@/components/bots/BotDialogs";
import { PluginNavGhost, PluginNavMenu, usePluginNavDrag, usePluginNavDrop } from "@/components/PluginNav";
import { PluginNavBadge, PluginStripes, usePluginWindows } from "@/components/PluginWindows";
import { CenterEditorSplit } from "@/components/CenterEditorSplit";
import { PaneZoomButton, ZoomPane } from "@/components/ZoomPane";
import { ProjectSidebar } from "@/components/ProjectSidebar";
import { SettingsDialog } from "@/components/settings/SettingsDialog";
import { ActivityButton } from "@/components/ActivityButton";
import { AssistantNewsButton } from "@/components/AssistantNewsButton";
import { AttentionButton } from "@/components/AttentionButton";
import { DndButton } from "@/components/DndButton";
import { Onboarding } from "@/components/Onboarding";
import { useSummaryReminder } from "@/lib/summary-reminder";
import type { SubagentRoute } from "@/components/SubagentScope";
import { conversationRoute } from "@/lib/chats";
import { useNoticeOpener } from "@/lib/notice-open";
import { lazyScreen as createLazyScreen } from "@/lib/lazy-screen";
import {
  useDaemonSync,
  useAgents,
  useProjects,
  useTask,
  useTasks,
  type Connection,
} from "@/lib/daemon";
import { SetupDialog } from "@/components/setup/SetupDialog";
import { compareIds } from "@/lib/compare";
import "@/lib/app-actions";
import { cx } from "@/lib/cx";
import { WorkspacePicker } from "@/components/WorkspacePicker";
import i18n, { applyLanguage } from "@/lib/i18n";
import { setItemTitles } from "@/lib/task-name";
import { UpdateUserSettingsContext, UserSettingsContext } from "@/lib/settings-context";
import { connectWallpaper, migrateWallpaper, noteWallpaperVersion, useGlassWallpaper } from "@/lib/glass-wallpaper";
import { useLinksInBrowser, useNativeBrowserLink } from "@/lib/native-browser";
import { usePlugins } from "@/lib/plugins";
import { AppIconSync } from "@/lib/app-icon";
import { applyAppearance, loadUserSettings, type UserSettings } from "@/lib/user-settings";
import { createSettingsSync } from "@/lib/settings-sync";
import { onAppSettingsChanged, settingsAccess } from "@/lib/app-settings";
import { getSidebarState, setLastLocation } from "@/lib/sidebar-state";
import { searchText, tableFiltersFromSearch, tableSearchFromFilters, validateRootSearch, validateStoreSearch, validateTaskTableSearch } from "@/router-search";
import { validateBoardSearch } from "@/lib/board-view-search";
import { BOT_TABS, type BotTab } from "@/lib/bots";
import { DocumentTitle } from "@/hooks/use-document-title";
import { useProviders } from "@/lib/providers";
import { TaskWorkspaceProvider } from "@/lib/task-workspace";
import { CloseGuard } from "@/components/CloseGuard";
import { AssistantNewsHost } from "@/lib/assistant-news";
import { DaemonOffline } from "@/components/DaemonBanner";
import { PreparingNotice } from "@/components/PreparingNotice";
import { useTray } from "@/lib/tray";
import { useOpeningLines } from "@/lib/opening-lines";
import { useWindowColor } from "@/lib/window-color";
import { UpdateButton, UpdateHost } from "@/components/UpdateDialog";
import { NewsHost } from "@/components/NewsDialog";
import { Brand, VersionMismatch } from "@/components/VersionStatus";
import { useVersions } from "@/lib/update";
import { splitSettings, useSaveRunDefaults, useSettingsWithRunDefaults } from "@/lib/run-choice";
import { panel, usePanel } from "@/lib/bottom-panel";
import { PLUGIN_WINDOW, isVisible, toolWindows, useLayout } from "@/lib/tool-windows";
import { useStripePlaces } from "@/lib/stripe-places";
import { tabIdentity, tabKeyOf } from "@/lib/workbench-tabs";
import { Workbench } from "@/components/workbench/Workbench";
import { WorkbenchSplitPane } from "@/components/workbench/SplitPane";
import { WorkbenchTabs } from "@/components/workbench/WorkbenchTabs";
import { screenChanged } from "@/lib/workspaces";
import { PlanPulse } from "@/components/PlanPulse";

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
const RemoteTaskScreen = lazyScreen(() => import("@/components/remote/RemoteTaskScreen").then((m) => m.RemoteTaskScreen));
const ConversationScreen = lazyScreen(() => import("@/components/ConversationScreen").then((m) => m.ConversationScreen));
const Orchestration = lazyScreen(() => import("@/components/Orchestration").then((m) => m.Orchestration));
const Board = lazyScreen(() => import("@/components/Board").then((m) => m.Board));
const SearchView = lazyScreen(() => import("@/components/SearchView").then((m) => m.SearchView));
const CompareView = lazyScreen(() => import("@/components/CompareView").then((m) => m.CompareView));
const LiveBoard = lazyScreen(() => import("@/components/live-wall/LiveBoard").then((m) => m.LiveBoard));
const TaskTable = lazyScreen(() => import("@/components/TaskTable").then((m) => m.TaskTable));
const ProjectView = lazyScreen(() => import("@/components/ProjectView").then((m) => m.ProjectView));
const ProjectConversation = lazyScreen(() => import("@/components/ProjectConversation").then((m) => m.ProjectConversation));
const SessionView = lazyScreen(() => import("@/components/SessionView").then((m) => m.SessionView));
const UsageView = lazyScreen(() => import("@/components/UsageView").then((m) => m.UsageView));
const NewChatScreen = lazyScreen(() => import("@/components/ChatScreen").then((m) => m.NewChatScreen));
const TerminalPage = lazyScreen(() => import("@/components/TerminalView").then((m) => m.TerminalPage), { preload: false });
const BotsScreen = lazyScreen(() => import("@/components/bots/BotsScreen").then((m) => m.BotsScreen));
const BotScreen = lazyScreen(() => import("@/components/bots/BotScreen").then((m) => m.BotScreen));
const LinksScreen = lazyScreen(() => import("@/components/bots/LinksScreen").then((m) => m.LinksScreen));
const AgentsScreen = lazyScreen(() => import("@/components/bots/AgentsScreen").then((m) => m.AgentsScreen));
const SchedulesScreen = lazyScreen(() => import("@/components/bots/SchedulesScreen").then((m) => m.SchedulesScreen));
const StoreScreen = lazyScreen(() => import("@/components/store/StoreScreen").then((m) => m.StoreScreen));
const WorkflowsScreen = lazyScreen(() => import("@/components/workflows/WorkflowsScreen").then((m) => m.WorkflowsScreen));
const WorkflowEditor = lazyScreen(() => import("@/components/workflows/WorkflowEditor").then((m) => m.WorkflowEditor));

function lazyScreen<P extends object>(load: () => Promise<ComponentType<P>>, options?: { preload: boolean }) {
  return createLazyScreen(load, { fallback: <ScreenLoading />, ...options });
}

function ScreenLoading() {
  const { t } = useTranslation();
  return <p role="status" className="text-muted-fg p-8 text-sm">{t("router.loadingScreen")}</p>;
}

function AppShell() {
  const { t } = useTranslation();
  const [local, setLocal] = useState(loadUserSettings);
  const [settingsReady, setSettingsReady] = useState(false);
  // A sincronização troca o valor sem efeito colateral dentro do atualizador do useState.
  const [settingsSync] = useState(() => {
    const access = settingsAccess();
    return {
      access,
      sync: createSettingsSync({
        access,
        onSettings: setLocal,
        onReady: () => setSettingsReady(true),
        onWallpaper: noteWallpaperVersion,
        migrateWallpaper,
        onError: (failure) => {
          if (failure.operation === "read") {
            toast.error(i18n.t("settings.readError"), { description: i18n.t("settings.readErrorDescription") });
          } else if (failure.code === "invalid") {
            toast.error(i18n.t("settings.refusedError"), { description: i18n.t("settings.refusedErrorDescription") });
          } else {
            toast.error(i18n.t("settings.saveError"), { description: i18n.t("settings.saveErrorDescription") });
          }
        },
      }),
    };
  });
  const { access, sync } = settingsSync;
  useEffect(() => {
    // Fora do inicializador do useState, que o StrictMode roda duas vezes.
    connectWallpaper(access);
    sync.start();
    const stopListening = onAppSettingsChanged(sync.changed);
    return () => {
      stopListening();
      sync.stop();
    };
  }, [access, sync]);
  const { settings, art, shell } = usePackageLook(useSettingsWithRunDefaults(local));
  const stopTrial = shell.stop;
  const saveRunDefaults = useSaveRunDefaults().mutate;
  // Funcional: duas mudanças no mesmo instante (um controle que grava dois campos) não se perdem.
  const updateSettings = useCallback((patch: Partial<UserSettings>) => {
    const { run, local: own } = splitSettings(patch);
    // Escolher outro tema, visual, companheiro ou ícone encerra a prévia da loja: ela cobriria a escolha.
    if (["preset", "liveSkin", "companion", "appIcon"].some((key) => key in own)) stopTrial();
    if (run) saveRunDefaults(run, { onError: (e) => toast.error(t("settings.runDefaultsError"), { description: e.message }) });
    if (Object.keys(own).length === 0) return;
    sync.change(own);
  }, [saveRunDefaults, stopTrial, t, sync]);
  useStripePlaces(settings.stripePlaces, settingsReady, updateSettings);
  useGlassWallpaper(settings);
  useLayoutEffect(() => applyAppearance(document.documentElement, settings), [settings]);
  useWindowColor(settings);
  useOpeningLines();
  useTray(settings.closeToTray, settings.language);
  useLayoutEffect(() => {
    const update = () => applyLanguage(settings.language);
    update();
    if (settings.language !== "system") return;
    window.addEventListener("languagechange", update);
    return () => window.removeEventListener("languagechange", update);
  }, [settings.language]);
  useRestoreLastLocation();
  setItemTitles(settings.taskItemTitle);
  useSummaryReminder(settings);
  const connection = useDaemonSync();
  useNoticeOpener();
  useProviders();
  const storeUpdates = usePackageUpdates(settings, connection === "online");
  useMovedMascots(local, connection === "online");
  const layout = useLayout();
  const pluginWindows = usePluginWindows(settings, updateSettings);
  const pluginNavDrag = usePluginNavDrag((key) => pluginWindows.navigation.find((a) => a.key === key)?.nav);
  const pluginNavDrop = usePluginNavDrop();
  const plugins = usePlugins().data;
  useNativeBrowserLink(plugins, settings.nativeBrowser, connection === "online");
  useLinksInBrowser(plugins, settings.nativeBrowser, settings.browserLinks, connection === "online");
  const sidebarCollapsed = !isVisible(layout, "projects");
  const panelState = usePanel();
  const fullscreen = panelState.open && panelState.maximized;
  useActionRouting();
  useLayoutEffect(
    () => configureShortcuts({ keymap: settings.keymap, enabled: settings.keyboardShortcuts }),
    [settings.keymap, settings.keyboardShortcuts],
  );
  useShortcutDispatcher();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const pluginParams = useParams({ strict: false }) as { pluginId?: string; screenId?: string };
  const pluginAction = pathname.startsWith("/plugins/")
    ? plugins?.find((p) => p.id === pluginParams.pluginId && p.status === "enabled")
      ?.actions?.find((a) => a.location === "screen" && a.id === pluginParams.screenId)
    : undefined;
  // A tela de plugin tem o mesmo tamanho na rota e na janela (`plugin:<plugin>/<tela>`); o Navegador fica sem área de zoom,
  // porque desenha uma página de verdade por fora do CSS. Trocar o id não remonta a tela quando a lista de plugins carrega.
  const zoomId = pathname.startsWith("/plugins/")
    ? pluginAction?.native_browser || !pluginParams.pluginId || !pluginParams.screenId
      ? null
      : `plugin:${pluginParams.pluginId}/${pluginParams.screenId}`
    : tabIdentity(tabKeyOf(pathname));
  const previousPath = useRef(pathname);
  // A troca de tela da abertura (a última tela, reaberta no lugar da inicial) não é uma navegação do usuário:
  // o painel em tela cheia gravado continua em tela cheia.
  const href = useRouterState({ select: (s) => s.location.href });
  const [startup] = useState(() => ({ restoring: restoresOtherPath(href) }));
  useLayoutEffect(() => {
    if (previousPath.current !== pathname) {
      screenChanged();
      if (startup.restoring) startup.restoring = false;
      else if (fullscreen) panel.setMaximized(false);
    }
    previousPath.current = pathname;
  }, [pathname, fullscreen, startup]);
  const botsArea = pathname === "/links" || pathname === "/agents";
  const navigate = useNavigate();
  // Os agents viraram uma tela da área de bots: a ação da paleta e os atalhos levam até ela.
  useDialogAction("tasks.presets", () => void navigate({ to: "/agents", search: (s) => validateRootSearch(s) }));
  return (
    <UserSettingsContext value={settings}>
    <PackageArtContext value={art}>
    <PackageShellContext value={shell}>
    <DocumentTitle settings={settings} />
    <AppIconSync />
    <TitleTooltip />
    <PluginNavGhost />
    <div className="relative flex h-dvh flex-col overflow-clip">
      {/* Os botões fixos ocupam uns 1100 px: com a barra de abas, a linha única só vale quando sobra largura para
          ela (o mesmo limite de `WorkbenchTabs`); antes disso, as abas ficam numa linha própria. */}
      <header className={cx(
        "app-header border-line flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-2 2xl:gap-4",
        settings.workbenchTabs ? "min-[1920px]:flex-nowrap" : "lg:flex-nowrap",
      )}>
        {/* Com as faixas, o botão "Projetos" da faixa alterna a lateral; sem elas, este é o único controle visível. */}
        {!settings.toolWindowStripes && (
          <Button
            aria-label={t(sidebarCollapsed ? "layout.showSidebar" : "layout.hideSidebar")}
            title={t(sidebarCollapsed ? "layout.showSidebar" : "layout.hideSidebar")}
            aria-pressed={!sidebarCollapsed}
            onClick={() => runAction("view.toggleSidebar", undefined, "button")}
            className="text-muted-fg -ml-1 border-transparent bg-transparent px-1.5 shadow-none"
          >
            {sidebarCollapsed ? <PanelLeftOpenIcon aria-hidden /> : <PanelLeftCloseIcon aria-hidden />}
          </Button>
        )}
        <Brand />
        <WorkspacePicker disabled={connection !== "online"} />
        <nav
          aria-label={t("nav.main")}
          {...pluginNavDrag}
          data-over={pluginNavDrop ? "" : undefined}
          className={cx(
            "flex items-center gap-0.5 border-[var(--av-border-subtle)] lg:border-l lg:pl-2",
            "data-over:bg-primary/10 data-over:rounded-md data-over:outline-2 data-over:outline-dashed data-over:outline-primary",
            settings.workbenchTabs
              ? "shrink-0"
              : "order-last w-full min-w-0 overflow-x-auto lg:order-none lg:w-auto",
          )}
        >
          {DESTINATIONS.map(([to, key, Icon]) => (
            <Button key={to} title={t(key)}
              render={<Link to={to} search={s => validateRootSearch(s)}
                activeOptions={to === "/" ? { exact: true, includeSearch: false } : undefined} />}
              className={cx(
                settings.workbenchTabs ? NAV_ICON_LINK : NAV_LINK,
                to === "/bots" && botsArea && (settings.workbenchTabs
                  ? "bg-[var(--av-surface,var(--ui-muted))] text-fg"
                  : "bg-[var(--av-surface,var(--ui-muted))] text-fg font-medium shadow-[inset_0_-2px_0_var(--ui-primary)]"),
              )}>
              <Icon aria-hidden className="size-4" />
              <span className={settings.workbenchTabs
                ? "sr-only"
                : cx("max-sm:sr-only", to !== "/orchestration" && "lg:max-[1320px]:sr-only",
                  (to === "/schedules" || to === "/usage" || to === "/store" || to === "/bots" || to === "/workflows") && "lg:max-[1560px]:sr-only")}>{t(key)}</span>
              {to === "/orchestration" && <span className={settings.workbenchTabs ? "absolute -end-1 -top-1 flex" : "contents"}><PlanPulse /></span>}
              {to === "/store" && storeUpdates > 0 && (
                <span title={t("store.updatesBadge", { count: storeUpdates })} className={cx("bg-primary size-2 shrink-0 rounded-pill", settings.workbenchTabs && "absolute end-0.5 top-0.5")}>
                  <span className="sr-only">{t("store.updatesBadge", { count: storeUpdates })}</span>
                </span>
              )}
            </Button>
          ))}
          {pluginWindows.navigation.map((a) => <PluginNavMenu key={a.key} item={a.nav}><Button data-plugin-link={a.key}
            render={<Link to="/plugins/$pluginId/$screenId" params={{ pluginId: a.plugin, screenId: a.id }} draggable={false} />}
            title={a.title} className={cx(settings.workbenchTabs ? NAV_ICON_LINK : NAV_LINK, "min-w-0 max-w-full")}>
            <a.Icon aria-hidden className="size-4" /> <span className={settings.workbenchTabs ? "sr-only" : "truncate"}>{a.label}</span>
            {a.badge && <span className={settings.workbenchTabs ? "absolute -end-0.5 -top-0.5 flex" : "flex"}><PluginNavBadge screen={a.key} /></span>}
          </Button></PluginNavMenu>)}
        </nav>
        {settings.workbenchTabs && <WorkbenchTabs pluginNavigation={pluginWindows.navigation} />}
        <div className="ml-auto flex max-w-full shrink-0 flex-wrap items-center justify-end gap-1 2xl:gap-2">
          <PaneZoomButton id={zoomId} />
          <CommandPalette />
          <ConnectionIndicator connection={connection} />
          <UpdateButton />
          <AttentionButton />
          {!settings.toolWindowStripes && settings.helpBot && <AssistantNewsButton />}
          <ActivityButton />
          {/* Com as faixas, os botões delas já abrem estas janelas; aqui seriam repetidos. */}
          {!settings.toolWindowStripes && <Button
            aria-label={t("panel.fullscreen")}
            title={t(fullscreen ? "panel.hide" : "panel.fullscreenHint")}
            aria-pressed={fullscreen}
            onClick={panel.toggleFullscreen}
            className="text-muted-fg aria-pressed:bg-muted aria-pressed:text-fg gap-1.5 border-transparent bg-transparent px-2 shadow-none"
          >
            <SquareTerminalIcon aria-hidden />
            <span className="hidden text-sm min-[1800px]:inline">{t("panel.consoleLabel")}</span>
          </Button>}
          <DndButton onlyActive />
          <PluginActionHost />
          <DocsDialog trigger={!settings.toolWindowStripes} pathname={pathname} maximized={layout.maximized} />
          <SettingsDialog settings={settings} onChange={updateSettings} />
          <DelegateDialog disabled={connection !== "online"} defaults={settings} />
          <BotDialogs />
        </div>
      </header>

      {connection === "connecting" && <PreparingNotice />}
      {connection === "online" && <VersionMismatch />}
      {connection === "offline" && <DaemonOffline />}

      <UpdateUserSettingsContext value={updateSettings}>
      <TrialBar />
      <main className="flex min-h-0 flex-1">
        <TaskWorkspaceProvider>
          <PluginStripes value={pluginWindows.stripes}>
          <Workbench
            available={["projects", "console", "services", "workItems", "activity", "review", ...(settings.helpBot ? ["help"] : []), ...Object.values(PLUGIN_WINDOW).filter((id) => pluginWindows.panels[id])]}
            stripes={settings.toolWindowStripes}
            split={settings.workbenchTabs ? <WorkbenchSplitPane /> : null}
            contents={{
              projects: (
                <ProjectSidebar
                  disabled={connection !== "online"}
                  indicator={settings.activityIndicator}
                  sessionActivity={settings.sessionActivity}
                />
              ),
              ...pluginWindows.panels,
              console: <Suspense fallback={null}><BottomPanel /></Suspense>,
              services: <Suspense fallback={null}><ServicesPanel /></Suspense>,
              workItems: <Suspense fallback={null}><WorkItemsPanel /></Suspense>,
              activity: <Suspense fallback={null}><ActivityPanel /></Suspense>,
              review: <Suspense fallback={null}><ReviewPanel /></Suspense>,
              help: <Suspense fallback={null}><HelpPanel onClose={() => toolWindows.hide("help")} /></Suspense>,
            }}
          >
            <CenterEditorSplit><ZoomPane id={zoomId} main><Outlet /></ZoomPane></CenterEditorSplit>
          </Workbench>
          </PluginStripes>
          <SetupDialog connection={connection} />
          <AssistantNewsHost />
          <CloseGuard />
          <UpdateHost />
          <NewsHost />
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
          <PackageActionHost />
          <ApiTokenActionHost />
          <ServiceActionHost />
          <PresetActionHost />
          <CliLinkActionHost />
          <JobActionHost />
        </TaskWorkspaceProvider>
      </main>
      </UpdateUserSettingsContext>
    </div>
    </PackageShellContext>
    </PackageArtContext>
    </UserSettingsContext>
  );
}

const DESTINATIONS = [
  ["/", "nav.home", HouseIcon],
  ["/chat", "nav.chat", MessageSquareIcon],
  ["/orchestration", "orch.nav", NetworkIcon],
  ["/board", "nav.board", SquareKanbanIcon],
  ["/live", "nav.live", RadioIcon],
  ["/bots", "nav.bots", BotMessageSquareIcon],
  ["/workflows", "nav.workflows", WorkflowIcon],
  ["/schedules", "nav.agenda", CalendarClockIcon],
  ["/usage", "nav.usage", ChartColumnIcon],
  ["/store", "nav.store", StoreIcon],
] as const;

const NAV_LINK =
  "text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] shrink-0 max-sm:px-2 lg:max-[1400px]:px-2 no-underline aria-[current=page]:bg-[var(--av-surface,var(--ui-muted))] aria-[current=page]:text-fg aria-[current=page]:font-medium aria-[current=page]:shadow-[inset_0_-2px_0_var(--ui-primary)] border-transparent bg-transparent shadow-none";

// Com a barra de abas ativa, a navegação do cabeçalho vira um lançador compacto de ícones na mesma altura dos demais botões.
const NAV_ICON_LINK =
  "text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] relative size-8 shrink-0 justify-center p-0 no-underline aria-[current=page]:bg-[var(--av-surface,var(--ui-muted))] aria-[current=page]:text-fg border-transparent bg-transparent shadow-none";

function ConnectionIndicator({ connection }: { connection: Connection }) {
  const { t } = useTranslation();
  const { daemon } = useVersions();
  const label = t(`router.${connection}`);
  const address = t("router.daemonAddress", { address: DAEMON_ADDR });
  return (
    <span
      // Conectado é o normal: só o leitor de tela ouve. Os outros estados aparecem, com o texto.
      className={cx("text-muted-fg flex shrink-0 items-center gap-1.5 text-xs whitespace-nowrap", connection === "online" && "sr-only")}
      title={[label, address, connection === "online" && daemon && `v${daemon}`].filter(Boolean).join(" · ")}
    >
      <span
        aria-hidden
        className={cx(
          "size-2 rounded-pill",
          connection === "connecting" && "bg-queued animate-pulse",
          connection === "offline" && "bg-failed",
        )}
      />
      <span>{label}</span>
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
        <FolderPlusIcon aria-hidden className="size-8" />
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

/** O subagente da CLI aberto ao lado da conversa (`?subagent=`). */
const validateSubagent = (search: Record<string, unknown>): { subagent?: string } =>
  typeof search.subagent === "string" && search.subagent ? { subagent: search.subagent } : {};

/**
 * A mesma tela em `/tasks/$taskId` e `/chat/$taskId`. O endereço segue o que a conversa é agora: um link para a
 * tarefa que é um chat continua no Chat, e o chat que virou tarefa passa para o endereço dela.
 */
function ConversationPage({ taskId, at, subagent }: { taskId: string; at: "tasks" | "chat"; subagent: SubagentRoute }) {
  const { data: task, isPending } = useTask(taskId);
  // A tela só monta com o endereço decidido: senão ela aparece aqui e monta de novo no endereço certo.
  if (isPending) return null;
  const home = task && conversationRoute(task);
  if (home && home !== `/${at}/$taskId`) {
    return <Navigate to={home} params={{ taskId }} search={(s) => s} replace />;
  }
  return <ConversationScreen taskId={taskId} subagent={subagent} />;
}

function TaskPage() {
  const { taskId } = taskRoute.useParams();
  const { subagent } = taskRoute.useSearch();
  const navigate = taskRoute.useNavigate();
  return <ConversationPage taskId={taskId} at="tasks"
    subagent={{ id: subagent, set: (id, replace) => void navigate({ search: (s) => ({ ...s, subagent: id }), replace }) }} />;
}

function PageNotFound() {
  const { t } = useTranslation();
  return <p className="text-muted-fg p-8 text-sm">{t("router.pageNotFound")}</p>;
}

function RouteError({ error, reset }: { error: unknown; reset: () => void }) {
  const { t } = useTranslation();
  const message = error instanceof Error ? error.message : typeof error === "string" ? error : null;
  return (
    <section className="space-y-2 p-8 text-sm">
      <p role="alert">{t("router.error")}</p>
      <Button onClick={reset}><RotateCwIcon aria-hidden /> {t("router.retry")}</Button>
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

const rootRoute = createRootRoute({
  component: AppShell,
  validateSearch: validateRootSearch,
  // O filtro da lateral vale em todas as telas: um link que não diz nada dele não o apaga.
  search: {
    middlewares: [({ search, next }) => {
      const result = next(search);
      return search.filter && !("filter" in result) ? { ...result, filter: search.filter } : result;
    }],
  },
});

const indexRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });

const taskRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/tasks/$taskId",
  validateSearch: validateSubagent,
  component: TaskPage,
});

// `remoteId`, e não `taskId`: quem lê o `taskId` da rota pede a tarefa em `/api/tasks`, onde esta não existe.
const remoteTaskRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/machines/$machineId/tasks/$remoteId",
  component: function RemoteTaskPage() {
    return <RemoteTaskScreen remoteId={remoteTaskRoute.useParams().remoteId} />;
  },
});

const orchestrationRoute = createRoute({ getParentRoute: () => rootRoute, path: "/orchestration", component: () => <Orchestration /> });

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
  // `project`: o projeto em foco de onde o chat foi aberto; a pasta começa nele. `workspace`: a conversa no espaço.
  validateSearch: (search: Record<string, unknown>): { project?: string; workspace?: string; coordinate?: boolean } => ({
    ...(typeof search.project === "string" && search.project ? { project: search.project } : {}),
    ...(typeof search.workspace === "string" && search.workspace ? { workspace: search.workspace } : {}),
    ...(search.coordinate === true ? { coordinate: true } : {}),
  }),
  component: function NewChatPage() {
    const { project, workspace, coordinate } = newChatRoute.useSearch();
    return <NewChatScreen key={`${project ?? ""}:${workspace ?? ""}`} projectId={project} workspaceId={workspace} coordinate={!workspace && coordinate} />;
  },
});

const chatRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/chat/$taskId",
  validateSearch: validateSubagent,
  component: () => {
    const { taskId } = chatRoute.useParams();
    const { subagent } = chatRoute.useSearch();
    const navigate = chatRoute.useNavigate();
    return <ConversationPage taskId={taskId} at="chat"
      subagent={{ id: subagent, set: (id, replace) => void navigate({ search: (s) => ({ ...s, subagent: id }), replace }) }} />;
  },
});

const searchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/search",
  validateSearch: (search: Record<string, unknown>): { q?: string } => {
    const q = searchText(search.q);
    return q ? { q } : {};
  },
  component: function SearchPage() {
    const { q } = searchRoute.useSearch();
    return <SearchView q={q ?? ""} />;
  },
});

const compareRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/compare",
  validateSearch: (search: Record<string, unknown>): { ids?: string } => ({
    ...(typeof search.ids === "string" && search.ids ? { ids: search.ids } : {}),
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

const liveRoute = createRoute({ getParentRoute: () => rootRoute, path: "/live", component: () => <LiveBoard /> });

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
  validateSearch: (search: Record<string, unknown>): { tab?: BotTab } => ({
    ...(BOT_TABS.some((tab) => tab === search.tab) && search.tab !== "overview" ? { tab: search.tab as BotTab } : {}),
  }),
  component: function BotPage() {
    const { botId } = botRoute.useParams();
    const search = botRoute.useSearch();
    const navigate = botRoute.useNavigate();
    return (
      <BotScreen
        key={botId}
        botId={botId}
        tab={search.tab ?? "overview"}
        onNavigate={(next) =>
          void navigate({
            search: (s) => ({
              ...validateRootSearch(s),
              ...(next.tab && next.tab !== "overview" ? { tab: next.tab } : {}),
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

const workflowsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/workflows",
  // A aba e a execução aberta ficam na URL: o Aguardando você e uma tarefa levam direto à execução.
  validateSearch: (search: Record<string, unknown>): { tab?: "runs"; run?: string } => ({
    ...(search.tab === "runs" ? { tab: "runs" as const } : {}),
    ...(search.tab === "runs" && typeof search.run === "string" && search.run ? { run: search.run } : {}),
  }),
  component: function WorkflowsPage() {
    const { tab, run } = workflowsRoute.useSearch();
    const navigate = workflowsRoute.useNavigate();
    return (
      <WorkflowsScreen tab={tab ?? "library"} run={run}
        onNavigate={(next) =>
          void navigate({ search: (s) => ({ ...validateRootSearch(s), ...(next.tab === "runs" ? { tab: "runs" as const, run: next.run } : {}) }) })} />
    );
  },
});

const storeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/store",
  validateSearch: validateStoreSearch,
  component: function StorePage() {
    const navigate = storeRoute.useNavigate();
    return <StoreScreen {...storeRoute.useSearch()}
      onNavigate={(next) => void navigate({ search: (s) => ({ ...validateRootSearch(s), ...validateStoreSearch({ ...next }) }) })} />;
  },
});

const workflowRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/workflows/$name",
  component: function WorkflowPage() {
    const { name } = workflowRoute.useParams();
    return <WorkflowEditor key={name} name={name} />;
  },
});

const routeTree = rootRoute.addChildren([
  indexRoute,
  newChatRoute,
  chatRoute,
  taskRoute,
  remoteTaskRoute,
  orchestrationRoute,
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
  storeRoute,
  workflowsRoute,
  workflowRoute,
]);

export function createAppRouter(history: RouterHistory) {
  return createRouter({
    routeTree,
    history,
    defaultNotFoundComponent: PageNotFound,
    defaultErrorComponent: RouteError,
  });
}

/** Põe a última tela no endereço antes de o roteador ler: a inicial não aparece no caminho até ela. */
function openAtLastLocation() {
  const last = lastLocationFor(window.location.hash.slice(1) || "/");
  if (last) window.history.replaceState(window.history.state, "", `#${last}`);
}
openAtLastLocation();

/** As telas em que se costuma parar, pelo começo do endereço. */
const OPENING_SCREENS: readonly (readonly [RegExp, { load: () => Promise<void> }])[] = [
  [/^\/(tasks|chat)\/[^/?]/, ConversationScreen],
  [/^\/machines\/[^/?]/, RemoteTaskScreen],
  [/^\/sessions\/[^/?]/, SessionView],
  [/^\/projects\/[^/?]/, ProjectView],
  [/^\/board/, Board],
  [/^\/live/, LiveBoard],
  [/^\/orchestration/, Orchestration],
];

/** O código da tela que vai abrir. Uma falha fica para a própria tela, que mostra o erro e tenta de novo. */
export async function loadOpeningScreen(path = window.location.hash.slice(1)) {
  await OPENING_SCREENS.find(([at]) => at.test(path))?.[1].load().catch(() => {});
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
  setActionRoute({
    pathname: location, params,
    navigate: (to, search) => void navigate({ to, search: (s) => ({ ...validateRootSearch(s), ...search }) }),
  });
}

/** A última tela, se o app que abre em `href` vai reabri-la no lugar da inicial. */
function lastLocationFor(href: string): string | null {
  const last = getSidebarState().last;
  // Terminais vivem na memória do daemon e podem não existir mais.
  return href === "/" && last && last !== "/" && !last.startsWith("/terminals/") ? last : null;
}

/** A abertura em `href` vai trocar de tela (e não só de filtro) ao reabrir a última? */
function restoresOtherPath(href: string): boolean {
  const last = lastLocationFor(href);
  return !!last && last.split(/[?#]/)[0] !== "/";
}

/** Reabre a última tela (tarefa, sessão, filtro) quando o app começa na tela inicial, e acompanha a navegação. */
function useRestoreLastLocation() {
  const navigate = useNavigate();
  const href = useRouterState({ select: (s) => s.location.href });
  const restored = useRef(false);
  useEffect(() => {
    if (!restored.current) {
      restored.current = true;
      const last = lastLocationFor(href);
      if (last) {
        void navigate({ href: last, replace: true });
        return;
      }
    }
    setLastLocation(href);
  }, [href, navigate]);
}
