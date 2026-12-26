import { useWorktreeEnd } from "@/lib/worktree-end";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowDownIcon, ArrowUpRightIcon, EllipsisIcon, PanelRightIcon, SquareIcon } from "lucide-react";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import { isIdle, type Task, type TaskEvent } from "@/api";
import { cx } from "@/lib/cx";
import { pointerFocusProps } from "@/lib/pointer-focus";
import { usePromoteChat, useTaskEvents, useTaskTree } from "@/lib/daemon";
import { ActionButton, ActionMenuItem } from "./ActionButton";
import { basename } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { readingMessage, rememberReading, restoreReading } from "@/lib/scroll-memory";
import { useTaskChat } from "@/lib/task-chat";
import { taskName } from "@/lib/task-name";
import { TaskFileLinks } from "@/components/FileLinks";
import { useTaskWorkspaceUpdate } from "@/lib/task-workspace";
import { subtaskFace, TaskCli, TaskFace, TaskFaceLine } from "./TaskFace";
import { Composer, useActiveSubtasks } from "./Composer";
import { PromoteChatButton, RenameTaskButton } from "./ConversationActions";
import { PluginChat, MessageActions, MessageDraft } from "./PluginSurfaces";
import { LiveTranscript } from "./Transcript";
import { RewindScope } from "./RewindMessage";
import { taskRoots } from "./ChangedFiles";
import { runDir } from "@/lib/run-command";
import { ConversationHeader } from "./ConversationHeader";
import { WaitReason } from "./WaitReason";
import { FailureHint } from "./FailureHint";
import { HandoffNote } from "./HandoffNote";
import { QuestionBadge } from "./QuestionBadge";
import { StallBadge } from "./StallBadge";
import { SubagentPanel } from "./SubagentPanel";
import { SubagentScope, useSubagents, type SubagentRoute } from "./SubagentScope";
import { TranscriptLevelMenu } from "./TranscriptLevelMenu";
import { useBotRequests } from "./BotRequestCards";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/**
 * Conversa de uma tarefa: transcript ao vivo e campo para continuar. `compact` (o bot de ajuda) tira
 * a pasta e a autonomia da barra e aperta as margens. O rascunho é o mesmo da tela da tarefa.
 */
export function ChatView({ task, compact = false, details, subagent }: {
  task: Task;
  compact?: boolean;
  /** O subagente aberto na URL, na tela de chat. */
  subagent?: SubagentRoute;
  /** Na tela de chat: o painel de detalhes ao lado, com o botão que o abre e fecha no cabeçalho. */
  details?: { open: boolean; toggle: () => void; render: (messages: ReadonlyArray<UIMessage>, events: TaskEvent[]) => ReactNode };
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const eventsQuery = useTaskEvents(task.id);
  const events = eventsQuery.data ?? [];
  const chat = useTaskChat(task, events);
  const subagents = useSubagents(task, chat.messages, events, subagent);
  const opened = subagents.opened && (
    <SubagentPanel key={subagents.opened.key} task={task} row={subagents.opened} onClose={subagents.close} overlay={!details} />
  );
  const update = useTaskWorkspaceUpdate(task);
  const running = !isIdle(task.status);
  const liveRunning = running || chat.optimisticRunning;
  const promote = usePromoteChat();
  const viewportRef = useRef<HTMLDivElement>(null);
  const restoredFor = useRef<string | null>(null);

  useLayoutEffect(() => {
    if (!eventsQuery.isSuccess || restoredFor.current === task.id) return;
    restoredFor.current = task.id;
    const el = viewportRef.current;
    if (!el || !readingMessage(task.id)) return;
    restoreReading(task.id, el);
    // O `stickToEnd` leva ao fim na primeira medição. Este observador nasceu depois do dele, então roda em seguida,
    // no mesmo quadro: a volta ao ponto de leitura solta o fim antes de a tela aparecer.
    const measured = new ResizeObserver(() => {
      measured.disconnect();
      restoreReading(task.id, el);
    });
    measured.observe(el);
    return () => measured.disconnect();
  }, [eventsQuery.isSuccess, task.id]);
  const spent = costText(taskParts(task), useCostDisplay());
  const closed = useWorktreeEnd(task).ended;
  // Rostos de quem entregou resultado (as subtarefas, como os pedidos a bots).
  const tree = useTaskTree(task).data;
  // Os pedidos a bots desta conversa: no histórico, pelo horário; "Responder ao bot" vai ao campo.
  const bots = useBotRequests(task, closed, (text) => update((state) => ({ ...state, message: text })));
  // Parar fica no campo (Esc); com subtarefas ativas, o campo não oferece, e o botão daqui cancela tudo.
  const activeBelow = useActiveSubtasks(task);
  const cancelAll = running && activeBelow;

  const view = (
    <div className="av-chat-reading grid h-full min-h-0 min-w-0 flex-1 grid-rows-[max-content_minmax(0,1fr)_max-content]">
      <ConversationHeader
        dense
        lead={<span className="flex items-center gap-1.5"><TaskFace task={task} metadata showName size="sm" status={task.status} /><TaskCli task={task} /></span>}
        title={!compact && (
          <span className="text-fg flex min-w-0 items-center gap-0.5">
            <TaskMenu task={task}><span className="truncate font-medium" title={task.prompt}>{taskName(task)}</span></TaskMenu>
            <RenameTaskButton task={task} />
          </span>
        )}
        status={<>
          {!compact && <code className="min-w-0 truncate font-mono" title={task.cwd}>{basename(task.cwd)}</code>}
          {!compact && <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>}
          {spent && <span className="tabular-nums">{spent}</span>}
          <WaitReason task={task} />
          {!compact && <StallBadge task={task} />}
          {!compact && <QuestionBadge task={task} />}
        </>}
        actions={<>
          {!compact && <PluginChat key={task.id} task={task.id}
            insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
            submit={closed ? undefined : chat.send} />}
          {cancelAll && (
            <ActionButton id="task.cancel" target={{ kind: "task", task }} className={cx(ghost, "text-failed text-xs")}>
              <SquareIcon aria-hidden className="size-3.5" /> {t("task.cancelAll")}
            </ActionButton>
          )}
          {details ? (
            <Menu>
              <MenuTrigger aria-label={t("task.moreActions")} title={t("task.moreActions")} className={ghost}>
                <EllipsisIcon aria-hidden className="size-4" />
              </MenuTrigger>
              <MenuContent className="min-w-44">
                {task.chat && (
                  <MenuItem disabled={promote.isPending} onSelect={() => promote.mutate(task.id)}>
                    {t("panel.promote")}
                  </MenuItem>
                )}
                <MenuItem onSelect={() => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s })}>
                  {t("panel.openFull")}
                </MenuItem>
                {["task.aside", "task.fork"].map((id) => <ActionMenuItem key={id} id={id} target={{ kind: "task", task }} />)}
              </MenuContent>
            </Menu>
          ) : (
            <>
              {task.chat ? <PromoteChatButton task={task} className={cx(ghost, "text-xs")} /> : <span>{t("panel.onBoard")}</span>}
              <Button
                className={cx(ghost, "text-xs")}
                onClick={() => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s })}
              >
                <ArrowUpRightIcon aria-hidden className="size-3.5" /> {t("panel.openFull")}
              </Button>
            </>
          )}
        </>}
        view={(!compact || details) && (
          <>
            {!compact && <TranscriptLevelMenu />}
            {details && (
              <Button
                aria-expanded={details.open}
                aria-label={t(details.open ? "chat.hideDetails" : "chat.showDetails")}
                title={t(details.open ? "chat.hideDetails" : "chat.showDetails")}
                onClick={details.toggle}
                className={ghost}
              >
                <PanelRightIcon aria-hidden className="size-3.5" />
              </Button>
            )}
          </>
        )}
      />
      <ScrollArea stickToEnd aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
        {/* Rola pelo teclado (é parada de tabulação); o clique não mostra o anel de foco (ver index.css). */}
        <ScrollAreaViewport
          ref={viewportRef}
          onScroll={(e) => rememberReading(task.id, e.currentTarget)}
          className="h-full overscroll-y-contain"
          {...pointerFocusProps}
        >
          <ScrollAreaContent className={cx("mx-auto flex max-w-4xl flex-col gap-4 py-3", compact ? "px-3" : "px-4")}>
            <HandoffNote task={task} />
            <MessageDraft cwd={task.cwd} update={closed ? undefined : update}>
              <RewindScope task={closed ? undefined : task} update={update}>
              <MessageActions key={task.id} task={compact ? undefined : task.id}>
                <TaskFileLinks task={task}>
                  <LiveTranscript windowed openAt={readingMessage(task.id)} streaming={running} key={task.id} messages={chat.messages} running={liveRunning} taskId={task.id} animateNew={eventsQuery.isSuccess} permissionDock roots={taskRoots(task)} runDir={runDir(task)}
                    face={<TaskFaceLine task={task} />} taskFace={(id) => subtaskFace(tree, id)} extras={bots.extras} />
                </TaskFileLinks>
              </MessageActions>
              </RewindScope>
            </MessageDraft>
            {!compact && <FailureHint task={task} />}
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
        task={task}
        startup={chat.startup}
        partialMode={chat.partialMode}
        history={chat.history}
        lastRequest={chat.lastRequest}
        closed={closed}
        onSend={chat.send}
        messages={chat.messages}
        continuing={bots.continuing}
        onContinuingChange={bots.setContinuing}
      />
    </div>
  );
  return (
    <SubagentScope scope={subagents.scope} moved={subagents.moved}>
      {/* Sem o painel ao lado (a janela de baixo, a ajuda), a conversa do subagente cobre a do chat. */}
      <div className={cx("relative flex h-full min-h-0 min-w-0", details ? "av-chat-layout" : "flex-1")}>
        {view}
        {opened || (details?.open && details.render(chat.messages, events))}
      </div>
    </SubagentScope>
  );
}
