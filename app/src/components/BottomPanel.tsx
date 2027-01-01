import { useScope } from "@/lib/workspaces";
import { targetAction } from "@/lib/context-menus/registry";
import { runAction } from "@/lib/actions";
import { TaskByIdMenu } from "@/components/menus/TaskMenu";
import type { Terminal } from "@xterm/xterm";
import { ActionMenu, MenuItems } from "./menus/ActionMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Maximize2Icon,
  MessageSquareIcon,
  Minimize2Icon,
  MinusIcon,
  PlusIcon,
  RotateCcwIcon,
  SquareTerminalIcon,
  XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger } from "@ui-sdk/react/menu";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { toast } from "@ui-sdk/react/toast";
import i18n from "@/lib/i18n";
import { AGENT_LABEL, api, isIdle, type AgentKind, type Task } from "@/api";
import { panel, usePanel, type PanelTab } from "@/lib/bottom-panel";
import { cx } from "@/lib/cx";
import { panelDraftScope } from "@/lib/drafts";
import { useAgents, useChats, useTask } from "@/lib/daemon";
import { basename } from "@/lib/format";
import { terminalsQuery, useOpenPanelTerminal } from "@/lib/terminals";
import { taskName } from "@/lib/task-name";
import { ChatView } from "./ChatView";
import { NewChatForm, useFolders } from "./NewChatForm";
import { TerminalMenu, terminalActions } from "./menus/TerminalMenu";
import { TerminalScreen } from "./TerminalView";
import { TAB_BAR_CLASS, TAB_BUTTON_CLASS, TAB_CLOSE_CLASS, TAB_WRAP_CLASS, middleClickClose, wheelSideways } from "./TabStrip";
import { PaneZoomButton, ZoomPane } from "./ZoomPane";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";
import { PlainButton } from "@/components/PlainButton";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** A conversa daqui tem o tamanho dela, e não o da mesma conversa na tela. */
const zoomIdOf = (tab: PanelTab) => `panel:${(tab.kind === "chat" ? tab.taskId : tab.terminalId) ?? tab.id}`;

/** O nome do chat (ou a primeira linha do pedido), curto, para o nome da aba e a lista de chats. */
export function chatTitle(task: Pick<Task, "prompt" | "title">): string {
  const line = taskName(task);
  return line.length > 40 ? `${line.slice(0, 39)}…` : line;
}

export function BottomPanel() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const state = usePanel();
  const folders = useFolders();
  const terminals = useQuery(terminalsQuery).data;
  const openTerminal = useOpenPanelTerminal();
  const active = state.tabs.find((tab) => tab.id === state.active) ?? null;

  const terminalOf = (tab: PanelTab | null) =>
    tab?.kind === "terminal" ? terminals?.find((term) => term.id === tab.terminalId) : undefined;

  const tabTarget = (tab: PanelTab | null) => {
    const index = tab ? state.tabs.findIndex((other) => other.id === tab.id) : -1;
    const term = terminalOf(tab);
    const others = tab ? state.tabs.filter((other) => other.id !== tab.id) : [];
    const right = index >= 0 ? state.tabs.slice(index + 1) : [];
    return {
      kind: "tab" as const,
      terminal: tab?.kind === "terminal",
      maximized: state.maximized,
      close: () => { if (tab) closeTab(tab); },
      closeOthers: others.length > 0 ? () => { for (const other of others) closeTab(other); } : undefined,
      closeRight: right.length > 0 ? () => { for (const other of right) closeTab(other); } : undefined,
      duplicate: term ? () => { void openTerminal(term.agent, term.cwd); } : undefined,
      restart: tab?.kind === "terminal" && term ? () => {
        void api.closeTerminal(term.id).catch(() => {});
        void qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
        panel.close(tab.id);
        void openTerminal(term.agent, term.cwd);
      } : undefined,
      copyPath: term ? () => {
        void navigator.clipboard?.writeText(term.cwd).then(() => toast.success(t("panel.pathCopied"))).catch(() => {});
      } : undefined,
      maximize: () => { if (tab && tab !== active) panel.select(tab.id); panel.setMaximized(!state.maximized); },
    };
  };

  const quickOpenTerminal = () => {
    const activeTerm = terminalOf(active);
    const cwd = activeTerm?.cwd ?? folders[0]?.path;
    if (cwd) void openTerminal(null, cwd);
  };

  return (
    <section aria-label={t("panel.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <Tabs
        value={state.active ?? undefined}
        onValueChange={(value) => typeof value === "string" && panel.select(value)}
        className="flex min-h-0 flex-1 flex-col"
      >
        <div
          className={TAB_BAR_CLASS}
          onDoubleClick={(e) => { if (e.target === e.currentTarget) quickOpenTerminal(); }}
        >
          {state.tabs.length > 0 ? (
            <TabsList
              ref={wheelSideways}
              aria-label={t("panel.tabs")}
              className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto overflow-y-hidden border-0"
              onDoubleClick={(e) => { if (e.target === e.currentTarget) quickOpenTerminal(); }}
            >
              {state.tabs.map((tab) => {
                const target = tabTarget(tab);
                const term = terminalOf(tab);
                const tabNode = (
                  <div className={TAB_WRAP_CLASS}>
                    <TabsTab
                      value={tab.id}
                      title={term ? term.cwd : undefined}
                      {...middleClickClose(() => closeTab(tab))}
                      className={TAB_BUTTON_CLASS}
                    >
                      <TabLabel tab={tab} />
                    </TabsTab>
                    <PlainButton
                      aria-label={t("panel.closeTab")}
                      title={t("panel.closeTab")}
                      {...targetAction(target, "close").button}
                      onClick={(e) => {
                        e.stopPropagation();
                        targetAction(target, "close").button.onClick();
                      }}
                      className={TAB_CLOSE_CLASS}
                    >
                      <XIcon aria-hidden className="size-3" />
                    </PlainButton>
                  </div>
                );
                return tab.kind === "chat" && tab.taskId
                  ? <TaskByIdMenu key={tab.id} id={tab.taskId} extra={<MenuItems target={target} />}>{tabNode}</TaskByIdMenu>
                  : <ActionMenu key={tab.id} target={target}>{tabNode}</ActionMenu>;
              })}
            </TabsList>
          ) : (
            <div className="flex min-w-0 items-center gap-1.5">
              <SquareTerminalIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
              <h2 className="truncate text-sm font-medium">{t("panel.consoleLabel")}</h2>
            </div>
          )}
          <div className="ms-auto flex shrink-0 items-center gap-1">
            {active && <PaneZoomButton id={zoomIdOf(active)} />}
            <NewMenu />
            <Button
              aria-label={t(state.maximized ? "panel.restore" : "panel.maximize")}
              title={t(state.maximized ? "panel.restore" : "panel.maximize")}
              {...targetAction(tabTarget(active), state.maximized ? "restore" : "maximize").button}
              className={ghost}
            >
              {state.maximized ? <Minimize2Icon aria-hidden className="size-4" /> : <Maximize2Icon aria-hidden className="size-4" />}
            </Button>
            <ToolWindowMenu id="console" />
            <Button aria-label={t("panel.hide")} title={t("panel.hide")} onClick={() => panel.setOpen(false)} className={ghost}>
              <MinusIcon aria-hidden className="size-4" />
            </Button>
          </div>
        </div>
        {state.tabs.length === 0 ? (
          <EmptyPanel />
        ) : (
          state.tabs.map((tab) => (
            // Terminais continuam montados ao trocar de aba: a tela não pisca nem reenvia o scrollback.
            <TabsPanel key={tab.id} value={tab.id} keepMounted={tab.kind === "terminal"} className="min-h-0 flex-1 p-0">
              <ZoomPane id={zoomIdOf(tab)}>
                {tab.kind === "terminal" ? <TerminalTab tabId={tab.id} terminalId={tab.terminalId} /> : <ChatTab tab={tab} />}
              </ZoomPane>
            </TabsPanel>
          ))
        )}
      </Tabs>
    </section>
  );
}

/** Fechar a aba de um terminal encerra o processo; a de um chat só sai da tela. */
function closeTab(tab: PanelTab) {
  // Se o daemon recusar, o processo continua rodando: a aba some, mas o aviso fica.
  if (tab.kind === "terminal") {
    void api.closeTerminal(tab.terminalId).catch((e: Error) => toast.error(i18n.t("terminal.closeError"), { description: e.message }));
  }
  panel.close(tab.id);
}

function TabLabel({ tab }: { tab: PanelTab }) {
  const { t } = useTranslation();
  const terminals = useQuery(terminalsQuery).data;
  const task = useTask(tab.kind === "chat" ? (tab.taskId ?? "") : "").data;
  if (tab.kind === "terminal") {
    const terminal = terminals?.find((term) => term.id === tab.terminalId);
    return (
      <>
        <SquareTerminalIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="truncate">
          {terminal?.agent ? AGENT_LABEL[terminal.agent] : t("panel.shell")}
          {terminal && ` · ${basename(terminal.cwd)}`}
          {terminal?.exit_code != null && <span className="text-muted-fg"> · {t("panel.ended")}</span>}
        </span>
      </>
    );
  }
  return (
    <>
      <MessageSquareIcon aria-hidden className="size-3.5 shrink-0" />
      <span className="truncate">{task ? chatTitle(task) : t("panel.newChat")}</span>
      {task && !isIdle(task.status) && <span aria-hidden className="bg-running size-1.5 shrink-0 rounded-pill" />}
    </>
  );
}

function NewMenu() {
  const { t } = useTranslation();
  const folders = useFolders();
  const agents = (useAgents().data ?? []).filter((agent) => agent.available);
  const chats = useChats(true, useScope().param).data ?? [];
  const openTerminal = useOpenPanelTerminal();
  const folderItems = (agent: AgentKind | null) =>
    folders.length === 0 ? (
      <MenuItem disabled>{t("panel.noFolders")}</MenuItem>
    ) : (
      folders.map((folder) => (
        <MenuItem key={folder.key} onSelect={() => void openTerminal(agent, folder.path)}>
          <span className="truncate" title={folder.path}>{folder.label}</span>
        </MenuItem>
      ))
    );

  return (
    <Menu>
      <MenuTrigger aria-label={t("panel.new")} title={t("panel.new")} className={ghost}>
        <PlusIcon aria-hidden className="size-4" />
      </MenuTrigger>
      <MenuContent className="min-w-56">
        <MenuItem onSelect={() => runAction("view.newChat", undefined, "menu")}>
          <MessageSquareIcon aria-hidden /> {t("panel.newChat")}
        </MenuItem>
        <MenuSub>
          <MenuSubTrigger>
            <SquareTerminalIcon aria-hidden /> {t("panel.newTerminal")}
          </MenuSubTrigger>
          <MenuSubContent className="min-w-56">{folderItems(null)}</MenuSubContent>
        </MenuSub>
        {agents.map((agent) => (
          <MenuSub key={agent.kind}>
            <MenuSubTrigger>
              <SquareTerminalIcon aria-hidden /> {t("panel.agentTerminal", { agent: AGENT_LABEL[agent.kind] })}
            </MenuSubTrigger>
            <MenuSubContent className="min-w-56">{folderItems(agent.kind)}</MenuSubContent>
          </MenuSub>
        ))}
        {chats.length > 0 && (
          <>
            <MenuSeparator />
            <MenuSub>
              <MenuSubTrigger>
                <MessageSquareIcon aria-hidden /> {t("panel.recentChats")}
              </MenuSubTrigger>
              <MenuSubContent className="max-h-80 min-w-64 overflow-y-auto">
                {chats.map((chat) => (
                  <MenuItem key={chat.id} onSelect={() => panel.openChat(chat.id)}>
                    <span className="truncate">{chatTitle(chat)}</span>
                  </MenuItem>
                ))}
              </MenuSubContent>
            </MenuSub>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

function EmptyPanel() {
  const { t } = useTranslation();
  const folders = useFolders();
  const openTerminal = useOpenPanelTerminal();
  const folder = folders[0];
  return (
    <div className="text-muted-fg flex flex-1 flex-col items-center justify-center gap-3 p-6 text-sm">
      <p>{t("panel.empty")}</p>
      <div className="flex flex-wrap justify-center gap-2">
        <Button onClick={() => runAction("view.newChat", undefined, "button")}>
          <MessageSquareIcon aria-hidden /> {t("panel.newChat")}
        </Button>
        <Button title={folder?.path} onClick={() => folder && void openTerminal(null, folder.path)} disabled={!folder}>
          <SquareTerminalIcon aria-hidden /> {folder ? t("panel.terminalIn", { name: folder.label }) : t("panel.newTerminal")}
        </Button>
      </div>
    </div>
  );
}

function TerminalTab({ tabId, terminalId }: { tabId: string; terminalId: string }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const terminals = useQuery(terminalsQuery);
  const terminal = terminals.data?.find((term) => term.id === terminalId);
  const [term, setTerm] = useState<Terminal>();
  const [exitCode, setExitCode] = useState<number | null>(null);
  const openTerminal = useOpenPanelTerminal();
  if (terminals.isPending) return null;
  if (!terminal) {
    return (
      <p role="status" className="text-muted-fg p-4 text-sm">
        {t("panel.terminalGone")}
      </p>
    );
  }
  const code = exitCode ?? terminal.exit_code;
  const restart = () => {
    void api.closeTerminal(terminal.id).catch(() => {});
    void qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
    panel.close(tabId);
    void openTerminal(terminal.agent, terminal.cwd);
  };
  return (
    <div className={cx("grid h-full min-h-0", code != null ? "grid-rows-[max-content_minmax(0,1fr)]" : "grid-rows-[minmax(0,1fr)]")}>
      <TerminalMenu term={term} cwd={terminal.cwd} exited={code != null} restart={restart} end={() => closeTab({ id: tabId, kind: "terminal", terminalId })}>
        {code != null && (
          <div className="text-muted-fg flex min-w-0 items-center gap-3 border-b border-[var(--av-border-subtle)] bg-[var(--av-chrome,var(--ui-background))] px-3 py-1 text-xs">
            <code className="min-w-0 truncate font-mono" title={terminal.cwd}>{terminal.cwd}</code>
            <span role="status">{t("terminal.exited", { code })}</span>
            <Button
              className={cx(ghost, "text-xs")}
              {...terminalActions(restart).reopen.button}
            >
              <RotateCcwIcon aria-hidden className="size-3.5" /> {t("terminal.reopen")}
            </Button>
          </div>
        )}
        <TerminalScreen onTerminal={setTerm}
          id={terminal.id}
          agent={terminal.agent != null}
          label={terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle")}
          onExit={setExitCode}
        />
      </TerminalMenu>
    </div>
  );
}

function ChatTab({ tab }: { tab: Extract<PanelTab, { kind: "chat" }> }) {
  if (!tab.taskId) return <NewChatForm key={tab.id} scope={panelDraftScope(tab.id)} onStarted={(task) => panel.bindChat(tab.id, task.id)} />;
  return <ChatConversation taskId={tab.taskId} />;
}

function ChatConversation({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const task = useTask(taskId);
  // A mesma conversa já aberta na tela não se repete aqui (dois campos com o mesmo rascunho). Em tela cheia o
  // painel cobre a tela, e aí ela aparece.
  const onScreen = useParams({ strict: false }).taskId === taskId;
  const { maximized } = usePanel();
  if (task.isPending) return null;
  if (onScreen && !maximized) {
    return (
      <p role="status" className="text-muted-fg p-4 text-sm">
        {t("panel.chatOnScreen")}
      </p>
    );
  }
  if (!task.data) {
    return (
      <p role="status" className="text-muted-fg p-4 text-sm">
        {t("panel.chatGone")}
      </p>
    );
  }
  return <ChatView task={task.data} />;
}
