import { useLayoutEffect, useState } from "react";
import {
  Navigate,
  Link,
  Outlet,
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  type RouterHistory,
  useLocation,
} from "@tanstack/react-router";
import { BotIcon } from "lucide-react";
import { DAEMON_ADDR } from "@/api";
import { DelegateDialog } from "@/components/DelegateDialog";
import { SessionsPage } from "@/components/SessionsPage";
import { applyFilter, TaskList } from "@/components/TaskList";
import { SettingsDialog } from "@/components/SettingsDialog";
import { TaskView } from "@/components/TaskView";
import { useDaemonSync, useTask, useTaskEvents, useTasks, type Connection } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { loadUserSettings, saveUserSettings } from "@/lib/user-settings";
import { validateRootSearch } from "@/router-search";

function AppShell() {
  const [settings, setSettings] = useState(loadUserSettings);
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.avTheme = settings.theme;
    return () => { delete root.dataset.avTheme; };
  }, [settings.theme]);
  const connection = useDaemonSync();
  const { data: tasks = [] } = useTasks();
  const count = (status: string) => tasks.filter((t) => t.status === status).length;
  const onTask = useLocation({ select: (location) => location.pathname.startsWith("/tasks/") });

  return (
    <div className="flex h-dvh flex-col">
      <header className="border-line flex flex-wrap items-center gap-x-4 gap-y-2 border-b px-4 py-2.5 md:gap-x-6">
        <div className="flex items-center gap-2 font-semibold tracking-tight">
          <span className="bg-primary/15 text-primary grid size-7 place-items-center rounded-lg">
            <BotIcon className="size-4" />
          </span>
          agent-vision
        </div>
        <nav aria-label="Navegação principal" className="flex items-center gap-1 text-sm">
          <Link
            to="/"
            activeOptions={{ exact: true }}
            activeProps={{ className: "bg-muted text-fg" }}
            className={cx("text-muted-fg rounded-md px-2 py-1.5 hover:bg-muted", onTask && "bg-muted text-fg")}
            aria-current={onTask ? "location" : undefined}
          >
            Tarefas
          </Link>
          <Link
            to="/sessions"
            activeProps={{ className: "bg-muted text-fg" }}
            className="text-muted-fg rounded-md px-2 py-1.5 hover:bg-muted"
          >
            Sessões
          </Link>
        </nav>
        <div className="text-muted-fg hidden items-center gap-4 text-sm sm:flex">
          <Stat value={count("running")} label="rodando" className="text-running" />
          <Stat value={count("completed")} label="concluídas" className="text-completed" />
          <Stat value={applyFilter(tasks, "failed").length} label="falhas" className="text-failed" />
        </div>
        <div className="ml-auto flex items-center gap-3">
          <ConnectionIndicator connection={connection} />
          <SettingsDialog settings={settings} onSave={(next) => {
            saveUserSettings(next);
            setSettings(next);
          }} />
          <DelegateDialog disabled={connection !== "online"} defaults={settings} />
        </div>
      </header>

      {connection === "offline" && (
        <p role="status" className="bg-failed/10 border-line border-b px-4 py-2 text-sm">
          Não foi possível conectar ao daemon em <code className="font-mono">{DAEMON_ADDR}</code>.
          Rode <code className="font-mono">av daemon</code> ou abra pelo app desktop. Tentando
          novamente…
        </p>
      )}

      <Outlet />
    </div>
  );
}

function TasksLayout() {
  return (
    <main className="grid min-h-0 flex-1 grid-rows-[40%_1fr] md:grid-cols-[minmax(300px,380px)_1fr] md:grid-rows-1">
      <TaskList />
      <Outlet />
    </main>
  );
}

function Stat({ value, label, className }: { value: number; label: string; className: string }) {
  return (
    <span>
      <strong className={cx("font-semibold tabular-nums", className)}>{value}</strong> {label}
    </span>
  );
}

function ConnectionIndicator({ connection }: { connection: Connection }) {
  const label = { online: "conectado", connecting: "conectando…", offline: "daemon offline" }[
    connection
  ];
  return (
    <span className="text-muted-fg flex items-center gap-1.5 text-xs" title={`daemon em ${DAEMON_ADDR}`}>
      <span
        aria-hidden
        className={cx(
          "size-2 rounded-full",
          connection === "online" && "bg-completed",
          connection === "connecting" && "bg-queued animate-pulse",
          connection === "offline" && "bg-failed",
        )}
      />
      {label}
    </span>
  );
}

function Home() {
  const { data: tasks, isPending } = useTasks();
  if (isPending) return null;
  const latest = tasks?.[0];
  if (latest) {
    return <Navigate to="/tasks/$taskId" params={{ taskId: latest.id }} search={(s) => s} replace />;
  }
  return (
    <section className="text-muted-fg flex flex-col items-center justify-center gap-2 p-8 text-center">
      <BotIcon className="size-8" />
      <h1 className="text-fg text-lg font-semibold">Nenhuma tarefa ainda</h1>
      <p className="text-sm">Delegue uma tarefa para um agent (atalho N) e acompanhe tudo por aqui.</p>
    </section>
  );
}

function TaskPage() {
  const { taskId } = taskRoute.useParams();
  const task = useTask(taskId);
  const events = useTaskEvents(taskId);
  if (task.isPending || events.isPending) return null;
  if (!task.data) {
    return (
      <section className="text-muted-fg p-8 text-center text-sm">Tarefa não encontrada.</section>
    );
  }
  return <TaskView key={taskId} task={task.data} events={events.data ?? []} />;
}

const rootRoute = createRootRoute({ component: AppShell, validateSearch: validateRootSearch });

const tasksLayoutRoute = createRoute({
  getParentRoute: () => rootRoute,
  id: "tasks",
  component: TasksLayout,
});

const indexRoute = createRoute({ getParentRoute: () => tasksLayoutRoute, path: "/", component: Home });

const taskRoute = createRoute({
  getParentRoute: () => tasksLayoutRoute,
  path: "/tasks/$taskId",
  component: TaskPage,
});

const sessionsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/sessions",
  component: SessionsPage,
});

const routeTree = rootRoute.addChildren([tasksLayoutRoute.addChildren([indexRoute, taskRoute]), sessionsRoute]);

export function createAppRouter(history: RouterHistory) {
  return createRouter({ routeTree, history });
}

// Hash history: o webview do Tauri serve só o index.html, sem fallback de rotas.
export const router = createAppRouter(createHashHistory());

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
