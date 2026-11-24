import { useLayoutEffect, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  Navigate,
  Outlet,
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  type RouterHistory,
} from "@tanstack/react-router";
import { BotIcon, FolderPlusIcon } from "lucide-react";
import { DAEMON_ADDR } from "@/api";
import { DelegateDialog } from "@/components/DelegateDialog";
import { ProjectSidebar } from "@/components/ProjectSidebar";
import { SessionView } from "@/components/SessionView";
import { SettingsDialog } from "@/components/SettingsDialog";
import { TaskView } from "@/components/TaskView";
import { TerminalPage } from "@/components/TerminalView";
import {
  useDaemonSync,
  useProjects,
  useTask,
  useTaskCounts,
  useTaskEvents,
  useTasks,
  type Connection,
} from "@/lib/daemon";
import { cx } from "@/lib/cx";
import i18n, { applyLanguage } from "@/lib/i18n";
import { applyAppearance, loadUserSettings, saveUserSettings, type UserSettings } from "@/lib/user-settings";
import { validateRootSearch } from "@/router-search";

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
  const connection = useDaemonSync();
  const { data: counts } = useTaskCounts();
  const completed = counts?.completed ?? 0;
  const failed = counts?.failed ?? 0;

  return (
    <div className="flex h-dvh flex-col overflow-clip">
      <header className="border-line flex flex-wrap items-center gap-x-4 gap-y-2 border-b px-4 py-2.5 md:gap-x-6">
        <div className="flex items-center gap-2 font-semibold tracking-tight">
          <span className="bg-primary/15 text-primary grid size-7 place-items-center rounded-lg">
            <BotIcon className="size-4" />
          </span>
          agent-vision
        </div>
        <div className="text-muted-fg hidden items-center gap-4 text-sm sm:flex">
          <Stat value={counts?.running ?? 0} label={t("router.running")} className="text-running" />
          <Stat value={completed} label={t("router.completed", { count: completed })} className="text-completed" />
          <Stat value={failed} label={t("router.failed", { count: failed })} className="text-failed" />
        </div>
        <div className="ml-auto flex items-center gap-3">
          <ConnectionIndicator connection={connection} />
          <SettingsDialog settings={settings} onPreview={setPreview} onSave={(next) => {
            saveUserSettings(next);
            setSettings(next);
          }} />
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

      <main className="grid min-h-0 flex-1 grid-rows-[minmax(0,40%)_minmax(0,1fr)] min-[720px]:grid-cols-[minmax(250px,300px)_minmax(0,1fr)] min-[720px]:grid-rows-[minmax(0,1fr)]">
        <ProjectSidebar disabled={connection !== "online"} indicator={appearance.activityIndicator} />
        <Outlet />
      </main>
    </div>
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
  return (
    <span
      className="text-muted-fg flex items-center gap-1.5 text-xs"
      title={t("router.daemonAddress", { address: DAEMON_ADDR })}
    >
      <span
        aria-hidden
        className={cx(
          "size-2 rounded-full",
          connection === "online" && "bg-completed",
          connection === "connecting" && "bg-queued animate-pulse",
          connection === "offline" && "bg-failed",
        )}
      />
      {t(`router.${connection}`)}
    </span>
  );
}

function Home() {
  const { t } = useTranslation();
  const { data: tasks, isPending } = useTasks();
  const projects = useProjects();
  if (isPending || projects.isPending) return null;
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
      </section>
    );
  }
  const latest = tasks?.[0];
  if (latest) {
    return <Navigate to="/tasks/$taskId" params={{ taskId: latest.id }} search={(s) => s} replace />;
  }
  return (
    <section className="text-muted-fg flex flex-col items-center justify-center gap-2 p-8 text-center">
      <BotIcon className="size-8" />
      <h1 className="text-fg text-lg font-semibold">{t("router.noTasks")}</h1>
      <p className="text-sm">{t("router.noTasksHelp")}</p>
    </section>
  );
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
