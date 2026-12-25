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
import { chatSlot, useChatLayout, type ChatPieces } from "./ChatSlots";
import { CustomizeChatItem } from "./ChatLayoutDialog";
import { Composer, useActiveSubtasks } from "./Composer";
import { PromoteChatButton, RenameTaskButton } from "./ConversationActions";
import { PluginChatPiece, MessageActions, MessageDraft } from "./PluginSurfaces";
import { LiveTranscript } from "./Transcript";
import { RewindScope } from "./RewindMessage";
import { taskRoots } from "./ChangedFiles";
import { ConversationHeader } from "./ConversationHeader";
import { WaitReason } from "./WaitReason";
import { FailureHint } from "./FailureHint";
import { HandoffNote } from "./HandoffNote";
import { QuestionBadge } from "./QuestionBadge";
import { StallBadge } from "./StallBadge";
import { TranscriptLevelMenu } from "./TranscriptLevelMenu";
import { useBotRequests } from "./BotRequestCards";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/**
 * Conversa de uma tarefa: transcript ao vivo e campo para continuar. `compact` (o bot de ajuda) tira
 * a pasta e a autonomia da barra e aperta as margens. O rascunho é o mesmo da tela da tarefa.
 */
export function ChatView({ task, compact = false, details }: {
  task: Task;
  compact?: boolean;
  /** Na tela de chat: o painel de detalhes ao lado, com o botão que o abre e fecha no cabeçalho. */
  details?: { open: boolean; toggle: () => void; render: (messages: ReadonlyArray<UIMessage>, events: TaskEvent[]) => ReactNode };
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const eventsQuery = useTaskEvents(task.id);
  const events = eventsQuery.data ?? [];
  const chat = useTaskChat(task, events);
  const update = useTaskWorkspaceUpdate(task);
  const running = !isIdle(task.status);
  const liveRunning = running || chat.optimisticRunning;
  const promote = usePromoteChat();
  const layout = useChatLayout();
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
  const closed = task.worktree != null && task.worktree.state !== "active";
  // Rostos de quem entregou resultado (as subtarefas, como os pedidos a bots).
  const tree = useTaskTree(task).data;
  // Os pedidos a bots desta conversa: no histórico, pelo horário; "Responder ao bot" vai ao campo.
  const bots = useBotRequests(task, closed, (text) => update((state) => ({ ...state, message: text })));
  // Parar fica no campo (Esc); com subtarefas ativas, o campo não oferece, e o botão daqui cancela tudo.
  const activeBelow = useActiveSubtasks(task);
  const cancelAll = running && activeBelow;

  // O bot de ajuda (`compact`) entrega só o essencial.
  const pieces: ChatPieces = {
    nodes: {
      folder: !compact && <code className="min-w-0 truncate font-mono" title={task.cwd}>{basename(task.cwd)}</code>,
      mode: !compact && <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>,
      cost: spent && <span className="tabular-nums">{spent}</span>,
      alerts: <>
        <WaitReason task={task} />
        {!compact && <StallBadge task={task} />}
        {!compact && <QuestionBadge task={task} />}
      </>,
      cancel: cancelAll && (
        <ActionButton id="task.cancel" target={{ kind: "task", task }} className={cx(ghost, "text-failed text-xs")}>
          <SquareIcon aria-hidden className="size-3.5" /> {t("task.cancelAll")}
        </ActionButton>
      ),
      // Com o painel de detalhes ao lado, estas duas ficam no menu.
      promote: !details && (task.chat ? <PromoteChatButton task={task} className={cx(ghost, "text-xs")} /> : <span>{t("panel.onBoard")}</span>),
      open: !details && (
        <Button
          className={cx(ghost, "text-xs")}
          onClick={() => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s })}
        >
          <ArrowUpRightIcon aria-hidden className="size-3.5" /> {t("panel.openFull")}
        </Button>
      ),
      more: details && (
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
            <CustomizeChatItem />
          </MenuContent>
        </Menu>
      ),
      level: !compact && <TranscriptLevelMenu />,
      details: details && (
        <Button
          aria-expanded={details.open}
          aria-label={t(details.open ? "chat.hideDetails" : "chat.showDetails")}
          title={t(details.open ? "chat.hideDetails" : "chat.showDetails")}
          onClick={details.toggle}
          className={ghost}
        >
          <PanelRightIcon aria-hidden className="size-3.5" />
        </Button>
      ),
    },
    plugin: compact ? undefined : (id, slot) => (
      <PluginChatPiece key={task.id} id={id} inline={slot === "above"} task={task.id}
        insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
        submit={closed ? undefined : chat.send} />
    ),
  };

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
        status={chatSlot(layout, "status", pieces)}
        actions={chatSlot(layout, "actions", pieces)}
        view={chatSlot(layout, "view", pieces)}
      />
      <ScrollArea stickToEnd aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
        {/* Rola pelo teclado (é parada de tabulação); o clique não mostra o anel de foco (ver index.css). */}
        <ScrollAreaViewport
          ref={viewportRef}
          onScroll={(e) => rememberReading(task.id, e.currentTarget)}
          className="h-full overscroll-y-contain"
          {...pointerFocusProps}
        >
          <ScrollAreaContent data-ui="messages" className={cx("mx-auto flex max-w-4xl flex-col gap-4 py-3", compact ? "px-3" : "px-4")}>
            <HandoffNote task={task} />
            <MessageDraft cwd={task.cwd} update={closed ? undefined : update}>
              <RewindScope task={closed ? undefined : task} update={update}>
              <MessageActions key={task.id} task={compact ? undefined : task.id}>
                <TaskFileLinks task={task}>
                  <LiveTranscript windowed openAt={readingMessage(task.id)} streaming={running} key={task.id} messages={chat.messages} running={liveRunning} taskId={task.id} animateNew={eventsQuery.isSuccess} permissionDock roots={taskRoots(task)}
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
        pieces={pieces}
      />
    </div>
  );
  if (!details) return view;
  return (
    <div className="av-chat-layout relative flex h-full min-h-0 min-w-0">
      {view}
      {details.open && details.render(chat.messages, events)}
    </div>
  );
}
