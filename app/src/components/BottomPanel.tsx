import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowDownIcon,
  ArrowUpRightIcon,
  ChevronDownIcon,
  Maximize2Icon,
  MessageSquareIcon,
  Minimize2Icon,
  PlusIcon,
  RotateCcwIcon,
  SendIcon,
  SquareIcon,
  SquareKanbanIcon,
  SquareTerminalIcon,
  XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger } from "@ui-sdk/react/menu";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, api, isTerminal, type AgentKind, type Autonomy, type Task } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { panel, usePanel, type PanelTab } from "@/lib/bottom-panel";
import { cx } from "@/lib/cx";
import {
  useAgents,
  useCancelTask,
  useChats,
  usePromoteChat,
  useProjects,
  useSubmitTask,
  useTask,
  useTaskEvents,
} from "@/lib/daemon";
import { basename, cost } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import { taskChatErrorKey, useTaskChat } from "@/lib/task-chat";
import { terminalsQuery } from "@/lib/terminals";
import { AgentChip } from "./StatusBadge";
import { Composer } from "./TaskView";
import { TerminalScreen } from "./TerminalView";
import { Transcript } from "./Transcript";

const AUTONOMIES: Autonomy[] = ["read_only", "edit", "full"];
const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Primeira linha do pedido, curta, para o nome da aba e a lista de chats. */
export function chatTitle(task: Pick<Task, "prompt">): string {
  const line = task.prompt.trim().split("\n")[0] ?? "";
  return line.length > 40 ? `${line.slice(0, 39)}…` : line;
}

interface Folder {
  key: string;
  label: string;
  path: string;
}

/** Onde abrir um terminal: a pasta da tarefa aberta (ou a worktree dela) e as dos projetos. */
function useFolders(): Folder[] {
  const { t } = useTranslation();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const taskId = /^\/tasks\/([^/]+)/.exec(pathname)?.[1] ?? "";
  const task = useTask(taskId).data;
  const projects = useProjects().data ?? [];
  const folders: Folder[] = [];
  if (task) {
    const dir = task.worktree?.state === "active" ? task.worktree.dir : task.cwd;
    folders.push({ key: "task", label: t("panel.taskFolder", { name: basename(dir) }), path: dir });
  }
  for (const project of projects) {
    if (!folders.some((f) => f.path === project.path)) {
      folders.push({ key: project.id, label: project.name, path: project.path });
    }
  }
  return folders;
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

  return (
    <section aria-label={t("panel.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <Tabs
        value={state.active ?? undefined}
        onValueChange={(value) => typeof value === "string" && panel.select(value)}
        className="flex min-h-0 flex-1 flex-col"
      >
        <div className="border-line flex min-w-0 items-center gap-1 border-b px-2 py-1">
          {state.tabs.length > 0 && (
            <TabsList aria-label={t("panel.tabs")} className="flex min-w-0 flex-1 overflow-x-auto">
              {state.tabs.map((tab) => (
                <TabsTab key={tab.id} value={tab.id} className="max-w-56 shrink-0 gap-1.5 px-2 py-1 text-xs">
                  <TabLabel tab={tab} />
                </TabsTab>
              ))}
            </TabsList>
          )}
          <div className="ms-auto flex shrink-0 items-center gap-1">
            <NewMenu />
            {active && (
              <Button aria-label={t("panel.closeTab")} title={t("panel.closeTab")} onClick={() => closeTab(active)} className={ghost}>
                <XIcon aria-hidden className="size-4" />
              </Button>
            )}
            <Button
              aria-label={t(state.maximized ? "panel.restore" : "panel.maximize")}
              title={t(state.maximized ? "panel.restore" : "panel.maximize")}
              onClick={() => panel.setMaximized(!state.maximized)}
              className={ghost}
            >
              {state.maximized ? <Minimize2Icon aria-hidden className="size-4" /> : <Maximize2Icon aria-hidden className="size-4" />}
            </Button>
            <Button aria-label={t("panel.hide")} title={t("panel.hide")} onClick={() => panel.setOpen(false)} className={ghost}>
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
  if (tab.kind === "terminal") void api.closeTerminal(tab.terminalId).catch(() => {});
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
      {task && !isTerminal(task.status) && <span aria-hidden className="bg-running size-1.5 shrink-0 rounded-pill" />}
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
        <MenuItem onSelect={() => panel.newChat()}>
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
        <Button onClick={() => panel.newChat()}>
          <MessageSquareIcon aria-hidden /> {t("panel.newChat")}
        </Button>
        <Button disabled={!folder} title={folder?.path} onClick={() => folder && void openTerminal(null, folder.path)}>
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
  return (
    <div className="grid h-full min-h-0 grid-rows-[max-content_minmax(0,1fr)]">
      <div className="text-muted-fg flex min-w-0 items-center gap-3 px-3 pt-1 text-xs">
        <code className="min-w-0 truncate font-mono" title={terminal.cwd}>{terminal.cwd}</code>
        {code != null && (
          <>
            <span role="status">{t("terminal.exited", { code })}</span>
            <Button
              className={cx(ghost, "text-xs")}
              onClick={() => {
                void api.closeTerminal(terminal.id).catch(() => {});
                void qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
                panel.close(tabId);
                void openTerminal(terminal.agent, terminal.cwd);
              }}
            >
              <RotateCcwIcon aria-hidden className="size-3.5" /> {t("terminal.reopen")}
            </Button>
          </>
        )}
      </div>
      <TerminalScreen
        id={terminal.id}
        label={terminal.agent ? t("terminal.title", { agent: AGENT_LABEL[terminal.agent] }) : t("terminal.shellTitle")}
        onExit={setExitCode}
      />
    </div>
  );
}

function ChatTab({ tab }: { tab: Extract<PanelTab, { kind: "chat" }> }) {
  if (!tab.taskId) return <NewChat tabId={tab.id} />;
  return <ChatConversation taskId={tab.taskId} />;
}

function NewChat({ tabId }: { tabId: string }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const folders = useFolders();
  const agents = (useAgents().data ?? []).filter((agent) => agent.available);
  const submit = useSubmitTask();
  const [agent, setAgent] = usePersistentState<AgentKind>("av.chatAgent", settings.agent);
  const [chosen, setChosen] = usePersistentState<string | null>("av.chatFolder", null);
  const [autonomy, setAutonomy] = useState<Autonomy>("read_only");
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState<string | null>(null);
  const folder = folders.find((f) => f.path === chosen) ?? folders[0];
  const agentOk = agents.some((a) => a.kind === agent);
  const canSend = !!folder && agentOk && prompt.trim() !== "" && !submit.isPending;

  const send = async () => {
    if (!canSend || !folder) return;
    setError(null);
    try {
      const task = await submit.mutateAsync({ agent, prompt: prompt.trim(), cwd: folder.path, autonomy, chat: true });
      panel.bindChat(tabId, task.id);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <form
      aria-label={t("panel.newChat")}
      className="mx-auto flex h-full w-full max-w-4xl flex-col justify-end gap-3 overflow-y-auto p-4"
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
    >
      <Field invalid={error != null}>
        <FieldLabel className="sr-only">{t("panel.chatPrompt")}</FieldLabel>
        <Textarea
          autoResize
          submitShortcut="enter"
          value={prompt}
          onValueChange={setPrompt}
          placeholder={t("panel.chatPlaceholder")}
          className="max-h-48 min-h-16 w-full"
        />
        <FieldDescription>{t("panel.chatHint")}</FieldDescription>
        {error && <FieldError match>{error}</FieldError>}
      </Field>
      <div className="flex flex-wrap items-center gap-2">
        <Select
          value={agentOk ? agent : null}
          onValueChange={(value) => typeof value === "string" && setAgent(value as AgentKind)}
          items={agents.map((a) => ({ value: a.kind, label: AGENT_LABEL[a.kind] }))}
          placeholder={t("delegate.agent")}
        >
          <SelectTrigger aria-label={t("delegate.agent")} className="min-w-0 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {agents.map((a) => (
              <SelectItem key={a.kind} value={a.kind}>{AGENT_LABEL[a.kind]}</SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select
          value={folder?.path ?? null}
          onValueChange={(value) => typeof value === "string" && setChosen(value)}
          items={folders.map((f) => ({ value: f.path, label: f.label }))}
          placeholder={t("delegate.chooseProject")}
        >
          <SelectTrigger aria-label={t("panel.folder")} className="max-w-64 min-w-0 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {folders.map((f) => (
              <SelectItem key={f.key} value={f.path}>{f.label}</SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select
          value={autonomy}
          onValueChange={(value) => typeof value === "string" && setAutonomy(value as Autonomy)}
          items={AUTONOMIES.map((a) => ({ value: a, label: t(`delegate.autonomy.${a}`) }))}
        >
          <SelectTrigger aria-label={t("delegate.autonomy")} className="min-w-0 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {AUTONOMIES.map((a) => (
              <SelectItem key={a} value={a}>{t(`delegate.autonomy.${a}`)}</SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Button type="submit" disabled={!canSend} className="bg-primary text-primary-fg border-primary ms-auto">
          <SendIcon aria-hidden /> {t("panel.chatSend")}
        </Button>
      </div>
    </form>
  );
}

function ChatConversation({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const task = useTask(taskId);
  if (task.isPending) return null;
  if (!task.data) {
    return (
      <p role="status" className="text-muted-fg p-4 text-sm">
        {t("panel.chatGone")}
      </p>
    );
  }
  return <ChatView task={task.data} />;
}

function ChatView({ task }: { task: Task }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const events = useTaskEvents(task.id).data ?? [];
  const chat = useTaskChat(task, events);
  const cancel = useCancelTask();
  const promote = usePromoteChat();
  const [message, setMessage] = useState("");
  const running = !isTerminal(task.status);
  const errorKey = taskChatErrorKey(chat.error);
  const spent = cost(task.cost_usd);

  return (
    <div className="grid h-full min-h-0 grid-rows-[max-content_minmax(0,1fr)_max-content]">
      <div className="border-line text-muted-fg flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 border-b px-4 py-1.5 text-xs">
        <AgentChip agent={task.agent} />
        <code className="min-w-0 truncate font-mono" title={task.cwd}>{basename(task.cwd)}</code>
        <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>
        {spent && <span className="tabular-nums">{spent}</span>}
        <div className="ms-auto flex items-center gap-1">
          {running && (
            <Button className={cx(ghost, "text-failed text-xs")} onClick={() => cancel.mutate(task.id)}>
              <SquareIcon aria-hidden className="size-3.5" /> {t("panel.stop")}
            </Button>
          )}
          {task.chat ? (
            <Button
              className={cx(ghost, "text-xs")}
              disabled={promote.isPending}
              title={t("panel.promoteHint")}
              onClick={() =>
                promote
                  .mutateAsync(task.id)
                  .then(() => toast.success(t("panel.promoted")))
                  .catch((e: Error) => toast.error(t("panel.promoteError"), { description: e.message }))
              }
            >
              <SquareKanbanIcon aria-hidden className="size-3.5" /> {t("panel.promote")}
            </Button>
          ) : (
            <span>{t("panel.onBoard")}</span>
          )}
          <Button
            className={cx(ghost, "text-xs")}
            onClick={() => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s })}
          >
            <ArrowUpRightIcon aria-hidden className="size-3.5" /> {t("panel.openFull")}
          </Button>
        </div>
      </div>
      <ScrollArea stickToEnd aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
        <ScrollAreaViewport className="h-full overscroll-y-contain">
          <ScrollAreaContent className="mx-auto flex max-w-4xl flex-col gap-4 px-4 py-3">
            <Transcript messages={chat.messages} running={running} showTechnical={false} />
          </ScrollAreaContent>
        </ScrollAreaViewport>
        <ScrollAreaScrollbar>
          <ScrollAreaThumb />
        </ScrollAreaScrollbar>
        <ScrollAreaScrollToEnd
          aria-label={t("task.scrollToEnd")}
          className="bg-bg absolute right-6 bottom-3 transition-opacity not-data-visible:pointer-events-none not-data-visible:opacity-0"
        >
          <ArrowDownIcon aria-hidden />
        </ScrollAreaScrollToEnd>
      </ScrollArea>
      <Composer
        text={message}
        setText={setMessage}
        inputRef={null}
        disabled={running}
        canContinue={task.session_id != null || running}
        closed={false}
        onSend={(text) => chat.sendMessage(text)}
        error={errorKey ? t(errorKey) : (chat.error?.message ?? null)}
      />
    </div>
  );
}
