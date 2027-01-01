import { useCallback, useEffect, useMemo, useRef, useState, type ComponentType, type ReactNode } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import {
  BotIcon,
  BotMessageSquareIcon,
  CalendarClockIcon,
  CheckIcon,
  ChartColumnIcon,
  Columns2Icon,
  FolderIcon,
  HistoryIcon,
  HouseIcon,
  LinkIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ListTodoIcon,
  MessageSquareIcon,
  MessageSquarePlusIcon,
  MessagesSquareIcon,
  NetworkIcon,
  MonitorIcon,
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
  StoreIcon,
} from "lucide-react";
import { Command, CommandEmpty, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger } from "@ui-sdk/react/menu";
import { Tabs, TabsList, TabsTab } from "@ui-sdk/react/tabs";
import { AGENT_LABEL, isAgentKind, type AgentKind, type Bot, type Project, type Task, type TaskStatus } from "@/api";
import { StatusDot } from "@/components/StatusBadge";
import { TAB_BUTTON_CLASS, TAB_CLOSE_CLASS, TAB_WRAP_CLASS, middleClickClose, wheelSideways } from "@/components/TabStrip";
import { useActionHandler } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useBots, useProjects, useRemoteTasks, useTask, useTasks } from "@/lib/daemon";
import { useLocalSession } from "@/lib/sessions";
import { taskOf } from "@/lib/remote-tasks";
import { taskName } from "@/lib/task-name";
import { seriesStyle } from "@/lib/usage";
import { startGroupDrag, startTabDrag, type Stop, type TabDrag } from "@/lib/tab-drag";
import { useOverflow } from "@/hooks/use-overflow";
import { DROP_PREVIEW, DragGhost } from "./DragGhost";
import { useFlip } from "@/lib/use-flip";
import { usePointerDrag, type DragPoint } from "@/lib/use-pointer-drag";
import { canSplit, shiftTarget, useWorkbenchTabs, visibleTabs, workbenchTabs, type TabGroup, type WorkbenchTab } from "@/lib/workbench-tabs";
import { useUserSettings } from "@/lib/settings-context";
import { PlainButton } from "@/components/PlainButton";
import { GroupChip, GroupEditor, GroupName, groupColor, groupLook } from "./TabGroups";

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
  "/store": { labelKey: "nav.store", Icon: StoreIcon },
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
      tooltip: task ? `${label} · ${t(`task.status.${task.status}`)}` : label,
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

interface TabMetaProps {
  tab: WorkbenchTab;
  maps: TabMaps;
  children: (meta: TabMeta) => ReactNode;
}

/** Resolve o título de uma sessão local sob demanda só quando a aba é de sessão. */
function SessionMeta({ tab, maps, agent, sessionId, children }: TabMetaProps & { agent: AgentKind; sessionId: string }) {
  const { t } = useTranslation();
  const { session } = useLocalSession(agent, sessionId);
  return children(resolveTabMeta(tab, maps, t, undefined, session?.title));
}

/** Resolve o título e estado vivo de qualquer tarefa/chat aberto, mesmo fora da primeira página de `useTasks`. */
function TaskMeta({ tab, maps, taskId, children }: TabMetaProps & { taskId: string }) {
  const { t } = useTranslation();
  const cached = maps.tasks.get(taskId);
  const query = useTask(cached ? "" : taskId);
  return children(resolveTabMeta(tab, maps, t, cached ?? query.data));
}

function RemoteMeta({ remoteId, children }: { remoteId: string; children: TabMetaProps["children"] }) {
  const remote = useRemoteTasks().data?.find((other) => other.id === remoteId);
  const label = remote ? taskName(taskOf(remote)) || remoteId.slice(0, 8) : remoteId.slice(0, 8);
  return children({ label, tooltip: remote ? `${label} · ${remote.machine_name}` : label, Icon: MonitorIcon });
}

/** O nome, o ícone e o estado de uma aba, na barra e na lista de abas. */
function TabMetaOf(props: TabMetaProps) {
  const { t } = useTranslation();
  const taskRoute = taskRouteOf(props.tab.key);
  if (taskRoute) return <TaskMeta {...props} taskId={taskRoute.id} />;
  const remoteId = /^\/machines\/[^/]+\/tasks\/([^/]+)$/.exec(props.tab.key)?.[1];
  if (remoteId) return <RemoteMeta remoteId={remoteId}>{props.children}</RemoteMeta>;
  const sessionRoute = sessionRouteOf(props.tab.key);
  if (sessionRoute) return <SessionMeta {...props} agent={sessionRoute.agent} sessionId={sessionRoute.id} />;
  return props.children(resolveTabMeta(props.tab, props.maps, t));
}

function TabIcon({ meta }: { meta: TabMeta }) {
  return meta.status
    ? <StatusDot status={meta.status} small className="shrink-0" />
    : <meta.Icon aria-hidden className="size-4 shrink-0 opacity-80" />;
}

interface TabItemProps {
  tab: WorkbenchTab;
  index: number;
  tabs: readonly WorkbenchTab[];
  /** As que aparecem na barra: é entre elas que a aba anda. */
  shown: readonly WorkbenchTab[];
  groups: readonly TabGroup[];
  onEditGroup: (id: string | null) => void;
  selected: boolean;
  inSplit: boolean;
  soleHome: boolean;
  hasClosed: boolean;
  maps: TabMaps;
  activeRef: React.RefObject<HTMLButtonElement | null>;
  onNavigateHref: (href: string | null) => void;
}

function WorkbenchTabItem(props: TabItemProps) {
  return <TabMetaOf tab={props.tab} maps={props.maps}>{(meta) => <TabItemView {...props} meta={meta} />}</TabMetaOf>;
}

function TabItemView({
  tab,
  index,
  tabs,
  shown,
  groups,
  onEditGroup,
  selected,
  inSplit,
  soleHome,
  hasClosed,
  activeRef,
  onNavigateHref,
  meta,
}: TabItemProps & { meta: TabMeta }) {
  const { t } = useTranslation();
  const canClose = !tab.pinned && !soleHome;
  const hasOthers = tabs.some((other) => other.key !== tab.key && !other.pinned);
  const hasRight = tabs.slice(index + 1).some((other) => !other.pinned);
  const hasAnyClosable = tabs.some((other) => !other.pinned) && !soleHome;
  const group = groups.find((g) => g.id === tab.group);
  const otherGroups = groups.filter((g) => g !== group);
  const look = groupLook(useUserSettings());

  return (
    <Menu>
      <MenuContextTrigger className="contents" aria-label={t("tabs.options", { title: meta.label })}>
        <div
          data-tab-key={tab.key}
          data-flip-id={tab.key}
          data-grouped={group ? "" : undefined}
          data-group-end={group && shown[shown.indexOf(tab) + 1]?.group !== group.id ? "" : undefined}
          style={group && seriesStyle(groupColor(group))}
          className={cx(
            TAB_WRAP_CLASS,
            // Com espaço, o nome aparece inteiro até 40rem; sem, as de nome longo encolhem antes de a barra rolar.
            meta.label.length > LONG_LABEL && "min-w-52 shrink!",
            look.mark,
            "data-group-end:before:rounded-e-sm data-group-end:before:end-0",
            "data-dragging:z-10 data-dragging:rounded-sm data-dragging:bg-[var(--av-surface,var(--ui-background))] data-dragging:shadow-md data-dragging:[&_*]:cursor-grabbing",
          )}
          {...(canClose ? middleClickClose(() => onNavigateHref(workbenchTabs.close(tab.key))) : {})}
        >
          <TabsTab
            ref={selected ? activeRef : undefined}
            value={tab.key}
            title={meta.tooltip}
            className={cx(
              TAB_BUTTON_CLASS,
              "mb-0 h-8 min-w-0 max-w-[40rem]! shrink! cursor-pointer select-none border-0 py-0 ps-2.5 font-normal pe-7 text-[13px] transition-colors",
              !canClose && !tab.pinned && "pe-3",
              look.selected,
            )}
          >
            <TabIcon meta={meta} />
            <span className="truncate">{meta.label}</span>
            {inSplit && <Columns2Icon aria-hidden className="text-primary size-3 shrink-0" />}
          </TabsTab>
          {tab.pinned ? (
            <PlainButton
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
            </PlainButton>
          ) : canClose ? (
            <PlainButton
              aria-label={t("tabs.closeTitle", { title: meta.label })}
              title={t("tabs.close")}
              onClick={(e) => {
                e.stopPropagation();
                onNavigateHref(workbenchTabs.close(tab.key));
              }}
              className={cx(TAB_CLOSE_CLASS, "end-1.5 size-5")}
            >
              <XIcon aria-hidden className="size-3.5" />
            </PlainButton>
          ) : null}
        </div>
      </MenuContextTrigger>
      <MenuContent className="min-w-48">
        {!selected && canSplit(tab.key) && (
          <MenuItem onSelect={() => workbenchTabs.openSplit(tab.key)}>
            {t(inSplit ? "tabs.closeSplit" : "tabs.openSplit")}
          </MenuItem>
        )}
        <MenuItem onSelect={() => workbenchTabs.togglePin(tab.key)}>
          {t(tab.pinned ? "tabs.unpin" : "tabs.pin")}
        </MenuItem>
        <MenuSeparator />
        {otherGroups.length === 0 ? (
          <MenuItem onSelect={() => onEditGroup(workbenchTabs.createGroup(tab.key))}>{t("tabs.group.new")}</MenuItem>
        ) : (
          <MenuSub>
            <MenuSubTrigger>
              {t(group ? "tabs.group.moveTo" : "tabs.group.addTo")}
              <ChevronRightIcon aria-hidden className="ms-auto size-3.5" />
            </MenuSubTrigger>
            <MenuSubContent>
              <MenuItem onSelect={() => onEditGroup(workbenchTabs.createGroup(tab.key))}>{t("tabs.group.newShort")}</MenuItem>
              <MenuSeparator />
              {otherGroups.map((other) => (
                <MenuItem key={other.id} onSelect={() => workbenchTabs.setGroup(tab.key, other.id)}>
                  <GroupName group={other} />
                </MenuItem>
              ))}
            </MenuSubContent>
          </MenuSub>
        )}
        {group && <MenuItem onSelect={() => workbenchTabs.setGroup(tab.key, null)}>{t("tabs.group.remove")}</MenuItem>}
        <MenuSeparator />
        {([["tabs.moveLeft", -1], ["tabs.moveRight", 1]] as const).map(([label, delta]) => (
          <MenuItem key={label} disabled={!shiftTarget(shown, tab.key, delta)} onSelect={() => void workbenchTabs.shift(tab.key, delta)}>
            {t(label)}
          </MenuItem>
        ))}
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

/** A partir de quantas letras o nome passa da largura mínima da aba (`min-w-52`): só essas podem encolher. */
const LONG_LABEL = 28;

/** Todas as abas abertas, com busca pelo nome: o caminho para as que não cabem na barra. */
function TabList({ tabs, groups, activeKey, maps, open, onOpenChange, onPick }: {
  tabs: readonly WorkbenchTab[];
  groups: readonly TabGroup[];
  activeKey: string | null;
  maps: TabMaps;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (href: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger aria-label={t("tabs.list")} title={t("tabs.list")}
        className="text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] grid size-8 shrink-0 place-items-center rounded-sm border-0 bg-transparent p-0 shadow-none">
        <ChevronDownIcon aria-hidden className="size-4" />
      </PopoverTrigger>
      <PopoverContent className="w-[min(24rem,90vw)]">
        <PopoverTitle className="sr-only">{t("tabs.list")}</PopoverTitle>
        <Command filter="contains" onAction={(key) => {
          const tab = tabs.find((item) => item.key === key);
          onOpenChange(false);
          if (tab) onPick(tab.href);
        }}>
          <CommandInput aria-label={t("tabs.listSearch")} placeholder={t("tabs.listSearch")} />
          <CommandEmpty>{t("tabs.listEmpty")}</CommandEmpty>
          <CommandList aria-label={t("tabs.bar")}>
            {tabs.map((tab) => {
              const group = groups.find((g) => g.id === tab.group);
              return <TabMetaOf key={tab.key} tab={tab} maps={maps}>{(meta) => (
                <CommandItem value={tab.key} label={meta.label} aria-current={tab.key === activeKey ? "page" : undefined}>
                  <TabIcon meta={meta} />
                  <span className="min-w-0 flex-1 truncate text-sm">{meta.label}</span>
                  {group && <GroupName group={group} className="text-muted-fg max-w-28 shrink-0 text-xs" />}
                  {tab.pinned && <PinIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />}
                  {tab.key === activeKey && <CheckIcon aria-hidden className="text-primary size-3.5 shrink-0" />}
                </CommandItem>
              )}</TabMetaOf>;
            })}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/** De que ponto da largura da visão principal em diante soltar a aba a abre ao lado. */
const SPLIT_FROM = 0.65;

/** A visão principal, se nela cabem duas telas lado a lado (a mesma largura em que o `Workbench` mostra a divisão). */
function splitArea(): DOMRect | null {
  if (window.innerWidth < 720) return null;
  const box = document.querySelector("[data-workbench-main]")?.parentElement?.getBoundingClientRect();
  return box && box.width > 0 ? box : null;
}

interface SplitDrop {
  tab: WorkbenchTab;
  area: DOMRect;
  x: number;
  y: number;
}

/** Enquanto a aba está sobre a direita da tela: o espaço que ela vai ocupar e o nome dela junto do ponteiro. */
function SplitPreview({ drop: { tab, area, x, y }, maps }: { drop: SplitDrop; maps: TabMaps }) {
  const { t } = useTranslation();
  return (
    <>
      <div aria-hidden data-split-preview="" className={cx(DROP_PREVIEW, "fixed")}
        style={{ left: area.left + area.width / 2, top: area.top + 4, width: area.width / 2 - 4, height: area.height - 8 }} />
      <TabMetaOf tab={tab} maps={maps}>{(meta) => <DragGhost icon={meta.Icon} label={meta.label} target={t("tabs.openSplit")} x={x} y={y} />}</TabMetaOf>
    </>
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
  const state = useWorkbenchTabs();
  const { tabs, activeKey, splitKey, closed } = state;
  const shown = visibleTabs(state);
  // Na ordem da barra, e não na de criação: o arraste mede as peças por ela.
  const startOf = (group: TabGroup) => tabs.findIndex((tab) => tab.group === group.id);
  const groups = state.groups.filter((group) => startOf(group) !== -1).sort((a, b) => startOf(a) - startOf(b));
  const [editing, setEditing] = useState<string | null>(null);
  const { data: tasks = [] } = useTasks();
  const { data: projects = [] } = useProjects();
  const { data: bots = [] } = useBots();
  const barRef = useRef<HTMLDivElement | null>(null);
  const activeRef = useRef<HTMLButtonElement>(null);
  // Quem muda de lugar (arraste, fixar, fechar a vizinha) desliza até a posição nova.
  const flipRef = useFlip<HTMLDivElement>({ enter: false });
  const { ref: overflowRef, ...overflow } = useOverflow();
  const setBar = useCallback((el: HTMLDivElement | null) => {
    barRef.current = el;
    flipRef(el);
    overflowRef(el);
    wheelSideways(el);
  }, [flipRef, overflowRef]);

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

  useActionHandler("tabs.moveLeft", () => !!activeKey && workbenchTabs.shift(activeKey, -1));
  useActionHandler("tabs.moveRight", () => !!activeKey && workbenchTabs.shift(activeKey, 1));

  const [listing, setListing] = useState(false);
  useActionHandler("tabs.list", () => {
    if (tabs.length === 0) return false;
    setListing(true);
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

  const dragging = useRef<TabDrag | null>(null);
  const area = useRef<DOMRect | null>(null);
  const [splitDrop, setSplitDrop] = useState<SplitDrop | null>(null);
  const finish = (commit: boolean) => {
    dragging.current?.end(commit);
    dragging.current = null;
    area.current = null;
    setSplitDrop(null);
  };
  /** A aba solta neste ponto abre ao lado? Só se há outra para ficar na visão principal. */
  const splitAt = (key: string, { x, y }: DragPoint): SplitDrop | null => {
    const box = area.current;
    const tab = tabs.find((item) => item.key === key);
    if (!box || !tab || !canSplit(key) || (key === activeKey && tabs.length < 2)) return null;
    return y > box.top && x > box.left + box.width * SPLIT_FROM ? { tab, area: box, x, y } : null;
  };
  // Só o botão da aba e o nome do grupo pegam: o × e o clique do meio continuam como são.
  const drag = usePointerDrag<{ tab: string } | { group: string }>({
    // Puxar para baixo também pega a aba, mas um clique tremido não.
    threshold: { x: 5, y: 16 },
    grab: (event) => {
      const handle = (event.target as Element).closest<HTMLElement>('[role="tab"]');
      const tab = handle?.closest<HTMLElement>("[data-tab-key]")?.dataset.tabKey;
      if (handle && tab) return { handle, item: { tab } };
      const chip = (event.target as Element).closest<HTMLElement>("[data-tab-group] button");
      const group = chip?.closest<HTMLElement>("[data-tab-group]")?.dataset.tabGroup;
      return chip && group ? { handle: chip, item: { group } } : null;
    },
    start: (item, point) => {
      const pinned = "tab" in item && !!tabs.find((tab) => tab.key === item.tab)?.pinned;
      const peers = shown.filter((tab) => !!tab.pinned === pinned);
      const stops = peers.map((tab): Stop => ({ tab: tab.key, group: tab.group }));
      if (!pinned) for (const group of groups) {
        const first = tabs.findIndex((tab) => tab.group === group.id);
        // Antes da primeira aba à vista que vem depois dele, seja ou não do grupo.
        const next = peers.find((tab) => tabs.indexOf(tab) >= first);
        const at = next ? stops.findIndex((stop) => "tab" in stop && stop.tab === next.key) : stops.length;
        stops.splice(at, 0, { chip: group.id, collapsed: !!group.collapsed, color: groupColor(group) });
      }
      const bar = barRef.current;
      dragging.current = !bar ? null : "tab" in item
        ? startTabDrag(bar, item.tab, stops, point.fromX, (drop) => workbenchTabs.drop(item.tab, drop))
        : startGroupDrag(bar, item.group, stops, point.fromX, (to) => workbenchTabs.moveGroup(item.group, to));
      area.current = splitArea();
    },
    move: (item, point) => {
      const next = "tab" in item ? splitAt(item.tab, point) : null;
      if (next) dragging.current?.rest();
      else dragging.current?.move(point.x);
      if (next || splitDrop) setSplitDrop(next);
    },
    drop: (item, point) => {
      if (!("tab" in item) || !splitAt(item.tab, point)) return finish(true);
      finish(false);
      const href = workbenchTabs.splitWith(item.tab);
      if (href) goHref(href);
    },
    cancel: () => finish(false),
  });
  // Uma aba abriu, fechou ou mudou de grupo no meio do arraste: as medidas não valem mais.
  const order = shown.map((tab) => `${tab.key}${tab.pinned ? "*" : ""}${tab.group ?? ""}`).join("\n");
  const { cancel: cancelDrag } = drag;
  useEffect(() => cancelDrag, [order]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div
      data-workbench-tabs=""
      className={cx(
        "flex min-w-0 shrink-0 items-center gap-1 min-[1920px]:flex-1 min-[1920px]:border-l min-[1920px]:border-[var(--av-border-subtle)] min-[1920px]:pl-2",
        // Sem abas, uma linha só para o "+" seria espaço perdido: ele fica junto dos botões.
        tabs.length > 0 && "order-last w-full min-[1920px]:order-none min-[1920px]:w-auto",
      )}
    >
      {/* As setas só movem o foco: escolher abre outra tela. */}
      <Tabs value={activeKey ?? null} activation="manual" className="contents"
        onValueChange={(key) => goHref(tabs.find((tab) => tab.key === key)?.href ?? null)}>
        <TabsList
          ref={setBar}
          {...drag.props}
          aria-label={t("tabs.bar")}
          data-more-start={overflow.start ? "" : undefined}
          data-more-end={overflow.end ? "" : undefined}
          /* `pe-0.5`: a marca do grupo passa 1 px da aba arrastada, e sem a folga ela contaria como aba escondida. */
          className="av-tab-bar av-tab-bar-scroll flex min-w-0 scroll-px-8 border-0 items-center gap-0.5 overflow-x-auto pe-0.5"
        >
          {tabs.flatMap((tab, index) => {
            const group = groups.find((g) => g.id === tab.group);
            const starts = group && tabs[index - 1]?.group !== group.id;
            return [
              starts && (
                <GroupChip key={`group:${group.id}`} group={group} count={tabs.filter((other) => other.group === group.id).length}
                  alone={!shown.some((other) => other.group === group.id)}
                  onEdit={() => setEditing(group.id)} />
              ),
              shown.includes(tab) && (
                <WorkbenchTabItem
                  key={tab.key}
                  tab={tab}
                  index={index}
                  tabs={tabs}
                  shown={shown}
                  groups={groups}
                  onEditGroup={setEditing}
                  selected={tab.key === activeKey}
                  inSplit={tab.key === splitKey}
                  soleHome={soleHome}
                  hasClosed={closed.length > 0}
                  maps={maps}
                  activeRef={activeRef}
                  onNavigateHref={goHref}
                />
              ),
            ];
          })}
        </TabsList>
      </Tabs>
      {(overflow.start || overflow.end || listing) && (
        <TabList tabs={tabs} groups={groups} activeKey={activeKey} maps={maps} open={listing} onOpenChange={setListing} onPick={goHref} />
      )}
      {groups.filter((group) => group.id === editing).map((group) => (
        <GroupEditor key={group.id} group={group} tabs={tabs} onClose={() => setEditing(null)} onNavigateHref={goHref} />
      ))}
      {splitDrop && <SplitPreview drop={splitDrop} maps={maps} />}
      <PlainButton
        aria-label={t("tabs.newChat")}
        title={t("tabs.newChat")}
        onClick={() => void navigate({ to: "/chat" })}
        className="text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] grid size-8 shrink-0 place-items-center rounded-sm transition-colors"
      >
        <PlusIcon aria-hidden className="size-4" />
      </PlainButton>
    </div>
  );
}
