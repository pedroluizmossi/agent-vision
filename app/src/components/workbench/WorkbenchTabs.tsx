import { useEffect, useMemo, useRef, useState, type ComponentType, type PointerEvent } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import {
  BotIcon,
  BotMessageSquareIcon,
  CalendarClockIcon,
  ChartColumnIcon,
  Columns2Icon,
  FolderIcon,
  HistoryIcon,
  HouseIcon,
  LinkIcon,
  ListTodoIcon,
  MessageSquareIcon,
  MessageSquarePlusIcon,
  MessagesSquareIcon,
  NetworkIcon,
  PinIcon,
  PlusIcon,
  PuzzleIcon,
  RadioIcon,
  SearchIcon,
  SquareKanbanIcon,
  SquareTerminalIcon,
  TableIcon,
  XIcon,
  type LucideIcon,
  WorkflowIcon,
} from "lucide-react";
import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator } from "@ui-sdk/react/menu";
import { AGENT_LABEL, isAgentKind, type AgentKind, type Bot, type Project, type Task, type TaskStatus } from "@/api";
import { StatusDot } from "@/components/StatusBadge";
import { TAB_BUTTON_CLASS, TAB_CLOSE_CLASS, TAB_WRAP_CLASS, middleClickClose } from "@/components/TabStrip";
import { useActionHandler } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useBots, useProjects, useTask, useTasks } from "@/lib/daemon";
import { useLocalSession } from "@/lib/sessions";
import { taskName } from "@/lib/task-name";
import { useFlip } from "@/lib/use-flip";
import { useWorkbenchTabs, workbenchTabs, type WorkbenchTab } from "@/lib/workbench-tabs";

export interface PluginTabEntry {
  plugin: string;
  id: string;
  label: string;
  Icon: ComponentType<{ className?: string; "aria-hidden"?: boolean }>;
}

interface TabMeta {
  label: string;
  tooltip: string;
  Icon: ComponentType<{ className?: string; "aria-hidden"?: boolean }>;
  status?: TaskStatus;
}

interface TabMaps {
  tasks: Map<string, Task>;
  projects: Map<string, Project>;
  bots: Map<string, Bot>;
  plugins: Map<string, PluginTabEntry>;
}

const STATIC_ROUTES: Record<string, { labelKey: string; Icon: LucideIcon }> = {
  "/": { labelKey: "nav.home", Icon: HouseIcon },
  "/chat": { labelKey: "chat.new", Icon: MessageSquarePlusIcon },
  "/orchestration": { labelKey: "orch.nav", Icon: NetworkIcon },
  "/board": { labelKey: "nav.board", Icon: SquareKanbanIcon },
  "/tasks": { labelKey: "table.title", Icon: TableIcon },
  "/live": { labelKey: "nav.live", Icon: RadioIcon },
  "/usage": { labelKey: "nav.usage", Icon: ChartColumnIcon },
  "/bots": { labelKey: "nav.bots", Icon: BotMessageSquareIcon },
  "/agents": { labelKey: "presets.title", Icon: BotIcon },
  "/links": { labelKey: "links.action.open", Icon: LinkIcon },
  "/schedules": { labelKey: "nav.agenda", Icon: CalendarClockIcon },
  "/workflows": { labelKey: "nav.workflows", Icon: WorkflowIcon },
  "/search": { labelKey: "search.title", Icon: SearchIcon },
  "/compare": { labelKey: "compare.title", Icon: Columns2Icon },
  "/sessions": { labelKey: "palette.sessions", Icon: HistoryIcon },
};

function taskRouteOf(key: string): { kind: "tasks" | "chat"; id: string } | null {
  const match = /^\/(tasks|chat)\/([^/]+)$/.exec(key);
  return match ? { kind: match[1] as "tasks" | "chat", id: match[2]! } : null;
}

function sessionRouteOf(key: string): { agent: AgentKind; id: string } | null {
  const match = /^\/sessions\/([^/]+)\/([^/]+)$/.exec(key);
  if (!match || !isAgentKind(match[1]!)) return null;
  return { agent: match[1] as AgentKind, id: match[2]! };
}

function resolveTabMeta(
  tab: WorkbenchTab,
  maps: TabMaps,
  t: TFunction,
  loadedTask?: Task | null,
  loadedSessionTitle?: string | null,
): TabMeta {
  const staticRoute = STATIC_ROUTES[tab.key];
  if (staticRoute) {
    const label = t(staticRoute.labelKey);
    return { label, tooltip: label, Icon: staticRoute.Icon };
  }

  const taskRoute = taskRouteOf(tab.key);
  if (taskRoute) {
    const task = loadedTask ?? maps.tasks.get(taskRoute.id);
    const isChat = taskRoute.kind === "chat" || !!task?.chat;
    const label = task
      ? (taskName(task) || (isChat ? t("nav.chat") : taskRoute.id.slice(0, 8)))
      : taskRoute.id.slice(0, 8);
    const Icon = isChat ? MessageSquareIcon : ListTodoIcon;
    return {
      label,
      tooltip: task ? `${label} · ${t(`status.${task.status}`)}` : label,
      Icon,
      status: task?.status,
    };
  }

  const workflowName = /^\/workflows\/([^/]+)$/.exec(tab.key)?.[1];
  if (workflowName) return { label: workflowName, tooltip: `${t("nav.workflows")} · ${workflowName}`, Icon: WorkflowIcon };

  const projectConvMatch = /^\/projects\/([^/]+)\/conversation$/.exec(tab.key);
  if (projectConvMatch) {
    const id = projectConvMatch[1]!;
    const project = maps.projects.get(id);
    const name = project?.name ?? id.slice(0, 8);
    const label = `${name} · ${t("nav.chat")}`;
    return { label, tooltip: label, Icon: MessagesSquareIcon };
  }

  const projectMatch = /^\/projects\/([^/]+)$/.exec(tab.key);
  if (projectMatch) {
    const id = projectMatch[1]!;
    const project = maps.projects.get(id);
    const label = project?.name ?? id.slice(0, 8);
    return { label, tooltip: project?.path ?? label, Icon: FolderIcon };
  }

  const boardProjectMatch = /^\/board\/([^/]+)$/.exec(tab.key);
  if (boardProjectMatch) {
    const id = boardProjectMatch[1]!;
    const project = maps.projects.get(id);
    const label = project ? `${project.name} · ${t("nav.board")}` : t("nav.board");
    return { label, tooltip: label, Icon: SquareKanbanIcon };
  }

  const botMatch = /^\/bots\/([^/]+)$/.exec(tab.key);
  if (botMatch) {
    const id = botMatch[1]!;
    const bot = maps.bots.get(id);
    const label = bot?.name ?? id.slice(0, 8);
    return { label, tooltip: label, Icon: BotMessageSquareIcon };
  }

  const sessionMatch = /^\/sessions\/([^/]+)\/([^/]+)$/.exec(tab.key);
  if (sessionMatch) {
    const [, agent, sessionId] = sessionMatch;
    const agentName = agent && isAgentKind(agent) ? AGENT_LABEL[agent] : agent;
    const label = loadedSessionTitle?.trim() || `${agentName} · ${sessionId!.slice(0, 8)}`;
    return { label, tooltip: `${label} · ${agentName}`, Icon: HistoryIcon };
  }

  const terminalMatch = /^\/terminals\/([^/]+)$/.exec(tab.key);
  if (terminalMatch) {
    const id = terminalMatch[1]!;
    const label = `${t("panel.terminal")} · ${id.slice(0, 8)}`;
    return { label, tooltip: label, Icon: SquareTerminalIcon };
  }

  const pluginMatch = /^\/plugins\/([^/]+)\/([^/]+)$/.exec(tab.key);
  if (pluginMatch) {
    const [, pluginId, screenId] = pluginMatch;
    const entry = maps.plugins.get(`${pluginId}/${screenId}`);
    if (entry) return { label: entry.label, tooltip: entry.label, Icon: entry.Icon };
    const label = `${pluginId}/${screenId}`;
    return { label, tooltip: label, Icon: PuzzleIcon };
  }

  return { label: tab.key, tooltip: tab.href, Icon: HouseIcon };
}

/** Resolve o título de uma sessão local sob demanda só quando a aba é de sessão. */
function SessionTabItem(props: TabItemProps & { agent: AgentKind; sessionId: string }) {
  const { session } = useLocalSession(props.agent, props.sessionId);
  return <TabItemView {...props} loadedSessionTitle={session?.title} />;
}

/** Resolve o título e estado vivo de qualquer tarefa/chat aberto, mesmo fora da primeira página de `useTasks`. */
function TaskTabItem(props: TabItemProps & { taskId: string }) {
  const cached = props.maps.tasks.get(props.taskId);
  const query = useTask(cached ? "" : props.taskId);
  return <TabItemView {...props} loadedTask={cached ?? query.data} />;
}

interface TabItemProps {
  tab: WorkbenchTab;
  index: number;
  tabs: readonly WorkbenchTab[];
  selected: boolean;
  inSplit: boolean;
  soleHome: boolean;
  hasClosed: boolean;
  maps: TabMaps;
  overKey: string | null;
  activeRef: React.RefObject<HTMLButtonElement | null>;
  onNavigateHref: (href: string | null) => void;
}

function WorkbenchTabItem(props: TabItemProps) {
  const taskRoute = taskRouteOf(props.tab.key);
  if (taskRoute) return <TaskTabItem {...props} taskId={taskRoute.id} />;
  const sessionRoute = sessionRouteOf(props.tab.key);
  if (sessionRoute) return <SessionTabItem {...props} agent={sessionRoute.agent} sessionId={sessionRoute.id} />;
  return <TabItemView {...props} />;
}

function TabItemView({
  tab,
  index,
  tabs,
  selected,
  inSplit,
  soleHome,
  hasClosed,
  maps,
  overKey,
  activeRef,
  onNavigateHref,
  loadedTask,
  loadedSessionTitle,
}: TabItemProps & { loadedTask?: Task | null; loadedSessionTitle?: string | null }) {
  const { t } = useTranslation();
  const meta = resolveTabMeta(tab, maps, t, loadedTask, loadedSessionTitle);
  const canClose = !tab.pinned && !soleHome;
  const hasOthers = tabs.some((other) => other.key !== tab.key && !other.pinned);
  const hasRight = tabs.slice(index + 1).some((other) => !other.pinned);
  const hasAnyClosable = tabs.some((other) => !other.pinned) && !soleHome;

  return (
    <Menu>
      <MenuContextTrigger className="contents" aria-label={t("tabs.options", { title: meta.label })}>
        <div
          data-tab-key={tab.key}
          data-flip-id={tab.key}
          data-drop-target={overKey === tab.key ? "" : undefined}
          className={cx(
            TAB_WRAP_CLASS,
            "data-[drop-target]:ring-primary data-[drop-target]:rounded-sm data-[drop-target]:ring-1",
          )}
          {...(canClose ? middleClickClose(() => onNavigateHref(workbenchTabs.close(tab.key))) : {})}
        >
          <button
            ref={selected ? activeRef : undefined}
            type="button"
            role="tab"
            aria-selected={selected}
            data-selected={selected ? "" : undefined}
            title={meta.tooltip}
            onClick={() => {
              if (!selected) onNavigateHref(tab.href);
            }}
            className={cx(
              TAB_BUTTON_CLASS,
              "h-8 max-w-52 cursor-pointer select-none py-0 ps-2.5 pe-7 text-[13px] transition-colors",
              !canClose && !tab.pinned && "pe-3",
            )}
          >
            {meta.status ? (
              <StatusDot status={meta.status} small className="shrink-0" />
            ) : (
              <meta.Icon aria-hidden className="size-4 shrink-0 opacity-80" />
            )}
            <span className="truncate">{meta.label}</span>
            {inSplit && <Columns2Icon aria-hidden className="text-primary size-3 shrink-0" />}
          </button>
          {tab.pinned ? (
            <button
              type="button"
              aria-label={t("tabs.unpinTitle", { title: meta.label })}
              title={t("tabs.unpin")}
              onClick={(e) => {
                e.stopPropagation();
                workbenchTabs.togglePin(tab.key);
              }}
              className={cx(
                TAB_CLOSE_CLASS,
                "end-1.5 size-5 opacity-75 hover:opacity-100",
              )}
            >
              <PinIcon aria-hidden className="size-3.5" />
            </button>
          ) : canClose ? (
            <button
              type="button"
              aria-label={t("tabs.closeTitle", { title: meta.label })}
              title={t("tabs.close")}
              onClick={(e) => {
                e.stopPropagation();
                onNavigateHref(workbenchTabs.close(tab.key));
              }}
              className={cx(TAB_CLOSE_CLASS, "end-1.5 size-5")}
            >
              <XIcon aria-hidden className="size-3.5" />
            </button>
          ) : null}
        </div>
      </MenuContextTrigger>
      <MenuContent className="min-w-48">
        {!selected && (
          <MenuItem onSelect={() => workbenchTabs.openSplit(tab.key)}>
            {t(inSplit ? "tabs.closeSplit" : "tabs.openSplit")}
          </MenuItem>
        )}
        <MenuItem onSelect={() => workbenchTabs.togglePin(tab.key)}>
          {t(tab.pinned ? "tabs.unpin" : "tabs.pin")}
        </MenuItem>
        <MenuSeparator />
        <MenuItem disabled={!canClose} onSelect={() => onNavigateHref(workbenchTabs.close(tab.key))}>
          {t("tabs.close")}
        </MenuItem>
        <MenuItem disabled={!hasOthers} onSelect={() => onNavigateHref(workbenchTabs.closeOthers(tab.key))}>
          {t("tabs.closeOthers")}
        </MenuItem>
        <MenuItem disabled={!hasRight} onSelect={() => onNavigateHref(workbenchTabs.closeRight(tab.key))}>
          {t("tabs.closeRight")}
        </MenuItem>
        <MenuItem disabled={!hasAnyClosable} onSelect={() => onNavigateHref(workbenchTabs.closeAll())}>
          {t("tabs.closeAll")}
        </MenuItem>
        {hasClosed && (
          <>
            <MenuSeparator />
            <MenuItem onSelect={() => {
              const reopened = workbenchTabs.reopenClosed();
              if (reopened) onNavigateHref(reopened.href);
            }}>
              {t("tabs.reopenAction")}
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

/**
 * Barra de abas única da área central do workbench (estilo navegador/IDE): acompanha a rota atual,
 * mostra o título e estado vivo das tarefas/chats abertos e permite alternar, fixar, reordenar e fechar telas.
 */
export function WorkbenchTabs({ pluginNavigation = [] }: { pluginNavigation?: readonly PluginTabEntry[] }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const href = useRouterState({ select: (s) => s.location.href });
  const { tabs, activeKey, splitKey, closed } = useWorkbenchTabs();
  const { data: tasks = [] } = useTasks();
  const { data: projects = [] } = useProjects();
  const { data: bots = [] } = useBots();
  const drag = useRef<{ id: number; key: string; x: number; moved: boolean } | null>(null);
  const suppressClick = useRef(false);
  const [overKey, setOverKey] = useState<string | null>(null);
  const activeRef = useRef<HTMLButtonElement>(null);
  // Quem muda de lugar (arraste, fixar, fechar a vizinha) desliza até a posição nova.
  const flipRef = useFlip<HTMLDivElement>({ enter: false });

  useEffect(() => {
    workbenchTabs.syncRoute(href);
  }, [href]);

  useEffect(() => {
    activeRef.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [activeKey]);

  const goHref = (nextHref: string | null) => {
    if (nextHref) void navigate({ href: nextHref });
  };

  useActionHandler("tabs.close", () => {
    if (!activeKey) return false;
    goHref(workbenchTabs.close(activeKey));
  });

  useActionHandler("tabs.next", () => {
    const next = workbenchTabs.step(1);
    if (!next) return false;
    goHref(next.href);
  });

  useActionHandler("tabs.prev", () => {
    const prev = workbenchTabs.step(-1);
    if (!prev) return false;
    goHref(prev.href);
  });

  useActionHandler("tabs.reopen", () => {
    const reopened = workbenchTabs.reopenClosed();
    if (!reopened) return false;
    goHref(reopened.href);
  });

  useActionHandler("tabs.togglePin", () => {
    if (!activeKey) return false;
    workbenchTabs.togglePin(activeKey);
  });

  useActionHandler("tabs.closeOthers", () => {
    if (!activeKey) return false;
    goHref(workbenchTabs.closeOthers(activeKey));
  });

  useActionHandler("tabs.closeAll", () => {
    goHref(workbenchTabs.closeAll());
  });

  const maps = useMemo<TabMaps>(() => ({
    tasks: new Map(tasks.map((task) => [task.id, task])),
    projects: new Map(projects.map((project) => [project.id, project])),
    bots: new Map(bots.map((bot) => [bot.id, bot])),
    plugins: new Map(pluginNavigation.map((entry) => [`${entry.plugin}/${entry.id}`, entry])),
  }), [tasks, projects, bots, pluginNavigation]);

  const soleHome = false;

  // O arraste nativo pode ser interceptado pela janela do desktop. Capture o ponteiro no botão
  // para receber a soltura mesmo fora da barra, sem interferir no × ou no clique do meio.
  const start = (event: PointerEvent<HTMLDivElement>) => {
    suppressClick.current = false;
    if (event.button !== 0 || event.pointerType === "touch") return;
    const button = (event.target as Element).closest<HTMLElement>('[role="tab"]');
    const key = button?.closest<HTMLElement>("[data-tab-key]")?.dataset.tabKey;
    if (!button || !key) return;
    button.setPointerCapture(event.pointerId);
    drag.current = { id: event.pointerId, key, x: event.clientX, moved: false };
  };

  const targetAt = (event: PointerEvent<HTMLDivElement>, key: string) => {
    const target = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-tab-key]");
    if (!target || !event.currentTarget.contains(target)) return null;
    const to = tabs.find((tab) => tab.key === target.dataset.tabKey);
    const from = tabs.find((tab) => tab.key === key);
    return from && to && from !== to && !!from.pinned === !!to.pinned ? to.key : null;
  };

  const cancel = () => {
    drag.current = null;
    setOverKey(null);
  };

  return (
    <div
      data-workbench-tabs=""
      className={cx(
        "flex min-w-0 shrink-0 items-center gap-1 min-[1920px]:flex-1 min-[1920px]:border-l min-[1920px]:border-[var(--av-border-subtle)] min-[1920px]:pl-2",
        // Sem abas, uma linha só para o "+" seria espaço perdido: ele fica junto dos botões.
        tabs.length > 0 && "order-last w-full min-[1920px]:order-none min-[1920px]:w-auto",
      )}
    >
      <div
        ref={flipRef}
        role="tablist"
        onPointerDown={start}
        onPointerMove={(event) => {
          const current = drag.current;
          if (!current || current.id !== event.pointerId) return;
          if (!current.moved && Math.abs(event.clientX - current.x) < 5) return;
          current.moved = true;
          setOverKey(targetAt(event, current.key));
        }}
        onPointerUp={(event) => {
          const current = drag.current;
          if (!current || current.id !== event.pointerId) return;
          if (current.moved) {
            suppressClick.current = true;
            const target = targetAt(event, current.key);
            if (target) workbenchTabs.move(current.key, target);
          }
          cancel();
        }}
        onPointerCancel={cancel}
        onLostPointerCapture={cancel}
        onClickCapture={(event) => {
          if (suppressClick.current && event.detail > 0) event.stopPropagation();
          suppressClick.current = false;
        }}
        aria-label={t("tabs.bar")}
        className="flex min-w-0 items-center gap-0.5 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      >
        {tabs.map((tab, index) => (
          <WorkbenchTabItem
            key={tab.key}
            tab={tab}
            index={index}
            tabs={tabs}
            selected={tab.key === activeKey}
            inSplit={tab.key === splitKey}
            soleHome={soleHome}
            hasClosed={closed.length > 0}
            maps={maps}
            overKey={overKey}
            activeRef={activeRef}
            onNavigateHref={goHref}
          />
        ))}
      </div>
      <button
        type="button"
        aria-label={t("tabs.newChat")}
        title={t("tabs.newChat")}
        onClick={() => void navigate({ to: "/chat" })}
        className="text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] grid size-8 shrink-0 place-items-center rounded-sm transition-colors"
      >
        <PlusIcon aria-hidden className="size-4" />
      </button>
    </div>
  );
}
