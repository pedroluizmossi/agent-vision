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
  ChevronDownIcon,
  Maximize2Icon,
  MessageSquareIcon,
  Minimize2Icon,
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
import { useAgents, useChats, useTask } from "@/lib/daemon";
import { basename } from "@/lib/format";
import { terminalsQuery } from "@/lib/terminals";
import { taskName } from "@/lib/task-name";
import { ChatView } from "./ChatView";
import { NewChatForm, useFolders } from "./NewChatForm";
import { TerminalMenu, terminalActions } from "./menus/TerminalMenu";
import { TerminalScreen } from "./TerminalView";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";
import { defineControl } from "@/lib/control-actions";

const hideAction = defineControl("bottomPanel.hide", "panel.hide");
const terminalAction = defineControl("bottomPanel.terminal", "contextMenu.actions");
const openChatAction = defineControl("bottomPanel.openChat", "contextMenu.actions");
const terminalInAction = defineControl("bottomPanel.terminalIn", "panel.terminalIn");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** O nome do chat (ou a primeira linha do pedido), curto, para o nome da aba e a lista de chats. */
export function chatTitle(task: Pick<Task, "prompt" | "title">): string {
  const line = taskName(task);
  return line.length > 40 ? `${line.slice(0, 39)}…` : line;
}

function useOpenPanelTerminal() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  return (agent: AgentKind | null, cwd: string) =>
    api
      .openTerminal({ agent, cwd, session_id: null, cols: 120, rows: 24 })
      .then(async (terminal) => {
        await qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
        panel.openTerminal(terminal.id);
      })
      .catch((e: Error) => toast.error(t("panel.terminalError"), { description: e.message }));
}

export function BottomPanel() {
  const { t } = useTranslation();
  const state = usePanel();
  const active = state.tabs.find((tab) => tab.id === state.active) ?? null;

  const tabTarget = (tab: PanelTab | null) => ({
    kind: "tab" as const, terminal: tab?.kind === "terminal", maximized: state.maximized,
    close: () => { if (tab) closeTab(tab); },
    maximize: () => { if (tab && tab !== active) panel.select(tab.id); panel.setMaximized(!state.maximized); },
  });

  return (
    <section aria-label={t("panel.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <Tabs
        value={state.active ?? undefined}
        onValueChange={(value) => typeof value === "string" && panel.select(value)}
        className="flex min-h-0 flex-1 flex-col"
      >
        <div className="border-line flex min-w-0 items-center gap-1 border-b px-2 py-1">
          {state.tabs.length > 0 && (
            <TabsList aria-label={t("panel.tabs")} className="flex min-w-0 flex-1 overflow-x-auto border-0">
              {state.tabs.map((tab) => {
                const target = tabTarget(tab);
                const label = <TabsTab value={tab.id} className="max-w-56 shrink-0 gap-1.5 px-2 py-1 text-xs">
                  <TabLabel tab={tab} />
                </TabsTab>;
                return tab.kind === "chat" && tab.taskId
                  ? <TaskByIdMenu key={tab.id} id={tab.taskId} extra={<MenuItems target={target} />}>{label}</TaskByIdMenu>
                  : <ActionMenu key={tab.id} target={target}>{label}</ActionMenu>;
              })}
            </TabsList>
          )}
          <div className="ms-auto flex shrink-0 items-center gap-1">
            <NewMenu />
            {active && (
              <Button aria-label={t("panel.closeTab")} title={t("panel.closeTab")} {...targetAction(tabTarget(active), "close").button} className={ghost}>
                <XIcon aria-hidden className="size-4" />
              </Button>
            )}
            <Button
              aria-label={t(state.maximized ? "panel.restore" : "panel.maximize")}
              title={t(state.maximized ? "panel.restore" : "panel.maximize")}
              {...targetAction(tabTarget(active), state.maximized ? "restore" : "maximize").button}
              className={ghost}
            >
              {state.maximized ? <Minimize2Icon aria-hidden className="size-4" /> : <Maximize2Icon aria-hidden className="size-4" />}
            </Button>
            <ToolWindowMenu id="console" />
            <Button aria-label={t("panel.hide")} title={t("panel.hide")} {...hideAction.button(() => panel.setOpen(false))} className={ghost}>
              <ChevronDownIcon aria-hidden className="size-4" />
            </Button>
          </div>
        </div>
        {state.tabs.length === 0 ? (
          <EmptyPanel />
        ) : (
          state.tabs.map((tab) => (
            // Terminais continuam montados ao trocar de aba: a tela não pisca nem reenvia o scrollback.
            <TabsPanel key={tab.id} value={tab.id} keepMounted={tab.kind === "terminal"} className="min-h-0 flex-1 p-0">
              {tab.kind === "terminal" ? <TerminalTab tabId={tab.id} terminalId={tab.terminalId} /> : <ChatTab tab={tab} />}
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
  const chats = useChats().data ?? [];
  const openTerminal = useOpenPanelTerminal();
  const folderItems = (agent: AgentKind | null) =>
    folders.length === 0 ? (
      <MenuItem disabled>{t("panel.noFolders")}</MenuItem>
    ) : (
      folders.map((folder) => (
        <MenuItem key={folder.key} {...terminalAction.item(() => void openTerminal(agent, folder.path))}>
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
                  <MenuItem key={chat.id} {...openChatAction.item(() => panel.openChat(chat.id))}>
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
        <Button title={folder?.path} {...terminalInAction.button(() => folder && void openTerminal(null, folder.path), { disabled: !folder })}>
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
    <div className="grid h-full min-h-0 grid-rows-[max-content_minmax(0,1fr)]">
      <TerminalMenu term={term} cwd={terminal.cwd} exited={code != null} restart={restart} end={() => closeTab({ id: tabId, kind: "terminal", terminalId })}><div className="text-muted-fg flex min-w-0 items-center gap-3 px-3 pt-1 text-xs">
        <code className="min-w-0 truncate font-mono" title={terminal.cwd}>{terminal.cwd}</code>
        {code != null && (
          <>
            <span role="status">{t("terminal.exited", { code })}</span>
            <Button
              className={cx(ghost, "text-xs")}
              {...terminalActions(restart).reopen.button}
            >
              <RotateCcwIcon aria-hidden className="size-3.5" /> {t("terminal.reopen")}
            </Button>
          </>
        )}
      </div>
      <TerminalScreen onTerminal={setTerm}
        id={terminal.id}
        label={terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle")}
        onExit={setExitCode}
      /></TerminalMenu>
    </div>
  );
}

function ChatTab({ tab }: { tab: Extract<PanelTab, { kind: "chat" }> }) {
  if (!tab.taskId) return <NewChatForm onStarted={(task) => panel.bindChat(tab.id, task.id)} />;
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
