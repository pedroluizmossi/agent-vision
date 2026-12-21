import { Suspense, lazy } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowLeftToLineIcon, Columns2Icon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { TaskView } from "@/components/TaskView";
import { useProjects, useTask, useTaskEvents } from "@/lib/daemon";
import { taskName } from "@/lib/task-name";
import { useWorkbenchTabs, workbenchTabs } from "@/lib/workbench-tabs";

const ChatScreen = lazy(() => import("@/components/ChatScreen").then((m) => ({ default: m.ChatScreen })));
const ProjectView = lazy(() => import("@/components/ProjectView").then((m) => ({ default: m.ProjectView })));
const Board = lazy(() => import("@/components/Board").then((m) => ({ default: m.Board })));
const SessionView = lazy(() => import("@/components/SessionView").then((m) => ({ default: m.SessionView })));

function SplitTask({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const task = useTask(taskId);
  const events = useTaskEvents(taskId);
  if (task.isPending || (task.data && events.isPending)) return null;
  if (!task.data) return <p className="text-muted-fg p-6 text-sm">{t("router.taskNotFound")}</p>;
  return <TaskView key={taskId} task={task.data} events={events.data ?? []} />;
}

function SplitTitle({ tabKey }: { tabKey: string }) {
  const { t } = useTranslation();
  const taskMatch = /^\/(tasks|chat)\/([^/]+)$/.exec(tabKey);
  const task = useTask(taskMatch ? taskMatch[2]! : "");
  const { data: projects = [] } = useProjects();
  if (taskMatch) {
    return <span className="truncate font-medium">{task.data ? taskName(task.data) : taskMatch[2]!.slice(0, 8)}</span>;
  }
  const projectMatch = /^\/(projects|board)\/([^/]+)$/.exec(tabKey);
  if (projectMatch) {
    const project = projects.find((p) => p.id === projectMatch[2]);
    return <span className="truncate font-medium">{project?.name ?? projectMatch[2]!.slice(0, 8)}</span>;
  }
  const sessionMatch = /^\/sessions\/([^/]+)\/([^/]+)$/.exec(tabKey);
  if (sessionMatch) {
    return <span className="truncate font-medium">{sessionMatch[2]!.slice(0, 8)}</span>;
  }
  return <span className="truncate font-medium">{tabKey || t("nav.home")}</span>;
}

function SplitContent({ tabKey }: { tabKey: string }) {
  const { t } = useTranslation();
  const taskMatch = /^\/tasks\/([^/]+)$/.exec(tabKey);
  if (taskMatch) return <SplitTask taskId={taskMatch[1]!} />;
  const chatMatch = /^\/chat\/([^/]+)$/.exec(tabKey);
  if (chatMatch) return <ChatScreen key={chatMatch[1]!} taskId={chatMatch[1]!} />;
  const projectMatch = /^\/projects\/([^/]+)$/.exec(tabKey);
  if (projectMatch) return <ProjectView key={projectMatch[1]!} projectId={projectMatch[1]!} />;
  const boardMatch = /^\/board\/([^/]+)$/.exec(tabKey);
  if (boardMatch) return <Board key={boardMatch[1]!} projectId={boardMatch[1]!} />;
  const sessionMatch = /^\/sessions\/([^/]+)\/([^/]+)$/.exec(tabKey);
  if (sessionMatch) return <SessionView key={`${sessionMatch[1]}:${sessionMatch[2]}`} agent={sessionMatch[1]!} sessionId={sessionMatch[2]!} />;
  return <p className="text-muted-fg p-6 text-sm">{t("router.pageNotFound")}</p>;
}

/**
 * Painel secundário do modo dividido (split view): exibe uma segunda aba lado a lado com a visão principal,
 * com botão para promover para a visão principal ou fechar a divisão.
 */
export function WorkbenchSplitPane() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { tabs, activeKey, splitKey } = useWorkbenchTabs();
  const tab = splitKey && splitKey !== activeKey ? tabs.find((item) => item.key === splitKey) : undefined;
  if (!tab) return null;

  return (
    <section
      aria-label={t("tabs.openSplit")}
      data-workbench-split=""
      className="border-line flex h-full min-h-0 w-1/2 min-w-[20rem] flex-col border-s"
    >
      <header className="border-line bg-[var(--av-chrome,var(--ui-background))] flex shrink-0 items-center gap-1.5 border-b px-2.5 py-1 text-xs">
        <Columns2Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
        <SplitTitle tabKey={tab.key} />
        <div className="ml-auto flex shrink-0 items-center gap-0.5">
          <Button
            type="button"
            aria-label={t("tabs.focusMain")}
            title={t("tabs.focusMain")}
            onClick={() => {
              workbenchTabs.closeSplit();
              void navigate({ href: tab.href });
            }}
            className="text-muted-fg hover:text-fg h-6 border-transparent bg-transparent px-1.5 shadow-none"
          >
            <ArrowLeftToLineIcon aria-hidden className="size-3.5" />
          </Button>
          <Button
            type="button"
            aria-label={t("tabs.closeSplit")}
            title={t("tabs.closeSplit")}
            onClick={() => workbenchTabs.closeSplit()}
            className="text-muted-fg hover:text-fg h-6 border-transparent bg-transparent px-1.5 shadow-none"
          >
            <XIcon aria-hidden className="size-3.5" />
          </Button>
        </div>
      </header>
      <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
        <Suspense fallback={null}>
          <SplitContent tabKey={tab.key} />
        </Suspense>
      </div>
    </section>
  );
}
