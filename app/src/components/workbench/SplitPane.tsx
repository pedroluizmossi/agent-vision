import { Suspense, lazy } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowLeftToLineIcon, Columns2Icon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { AGENT_LABEL, type AgentKind } from "@/api";
import { useProjects, useTask } from "@/lib/daemon";
import { useLocalSession } from "@/lib/sessions";
import { taskName } from "@/lib/task-name";
import { tabIdentity, useWorkbenchTabs, workbenchTabs } from "@/lib/workbench-tabs";
import { PaneZoomButton, ZoomPane } from "../ZoomPane";

const ConversationScreen = lazy(() => import("@/components/ConversationScreen").then((m) => ({ default: m.ConversationScreen })));
const ProjectView = lazy(() => import("@/components/ProjectView").then((m) => ({ default: m.ProjectView })));
const Board = lazy(() => import("@/components/Board").then((m) => ({ default: m.Board })));
const SessionView = lazy(() => import("@/components/SessionView").then((m) => ({ default: m.SessionView })));

function SessionTitle({ agent, id }: { agent: AgentKind; id: string }) {
  const { session } = useLocalSession(agent, id);
  return <span className="truncate font-medium">{session?.title?.trim() || `${AGENT_LABEL[agent] ?? agent} · ${id.slice(0, 8)}`}</span>;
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
    const name = project?.name ?? projectMatch[2]!.slice(0, 8);
    return <span className="truncate font-medium">{projectMatch[1] === "board" ? `${name} · ${t("nav.board")}` : name}</span>;
  }
  const sessionMatch = /^\/sessions\/([^/]+)\/([^/]+)$/.exec(tabKey);
  if (sessionMatch) {
    return <SessionTitle agent={sessionMatch[1] as AgentKind} id={sessionMatch[2]!} />;
  }
  return <span className="truncate font-medium">{tabKey || t("nav.home")}</span>;
}

function SplitContent({ tabKey }: { tabKey: string }) {
  const { t } = useTranslation();
  const taskMatch = /^\/(?:tasks|chat)\/([^/]+)$/.exec(tabKey);
  if (taskMatch) return <ConversationScreen taskId={taskMatch[1]!} />;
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
          <PaneZoomButton id={tabIdentity(tab.key)} className="h-6" />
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
      <div className="min-h-0 min-w-0 flex-1">
        <ZoomPane id={tabIdentity(tab.key)}>
          <Suspense fallback={null}>
            <SplitContent tabKey={tab.key} />
          </Suspense>
        </ZoomPane>
      </div>
    </section>
  );
}
