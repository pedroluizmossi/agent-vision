import { TaskMenu } from "@/components/menus/TaskMenu";
import type { ReactNode } from "react";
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
import { isIdle, isSettled, type Task, type TaskEvent } from "@/api";
import { cx } from "@/lib/cx";
import { pointerFocusProps } from "@/lib/pointer-focus";
import { usePromoteChat, useTaskEvents, useTaskTree } from "@/lib/daemon";
import { useKeptWork } from "@/lib/daemon/workflows";
import { ActionButton, ActionMenuItem } from "./ActionButton";
import { agentDir } from "@/lib/agent-folder";
import { basename } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { useReadingPoint } from "@/hooks/use-reading-point";
import { useScrollToEnd } from "@/hooks/use-scroll-to-end";
import { useCallInLine, useTurnLine } from "@/hooks/use-turn-line";
import { CallInStatusLine } from "@/lib/turn-status";
import { conversationRoute } from "@/lib/chats";
import { toldScreen } from "@/lib/own-text";
import { splitScreen } from "@/lib/screen-line";
import { useTaskChat } from "@/lib/task-chat";
import { messageText } from "@/lib/transcript";
import { taskName } from "@/lib/task-name";
import { TaskFileLinks } from "@/components/FileLinks";
import { useTaskWorkspaceUpdate } from "@/lib/task-workspace";
import { McpAppConversation, useMcpAppConversation } from "@/lib/mcp-apps";
import { subtaskFace, TaskCli, TaskFace, TaskFaceLine } from "./TaskFace";
import { Composer, useActiveSubtasks } from "./Composer";
import { PromoteChatButton, RenameTaskButton } from "./ConversationActions";
import { PluginChat, PluginChatBanner, PluginChatHeader, MessageActions, MessageDraft } from "./PluginSurfaces";
import { SelectionActions } from "./SelectionActions";
import { LiveTranscript } from "./Transcript";
import { RewindScope } from "./RewindMessage";
import { taskRoots } from "./ChangedFiles";
import { runDir } from "@/lib/run-command";
import { ConversationHeader } from "./ConversationHeader";
import { StartNowButton, WaitReason, waitText } from "./WaitReason";
import { FailureHint } from "./FailureHint";
import { HeldDelivery } from "./ConversationNotices";
import { Watches } from "./Watches";
import { ResumeInterrupted } from "./ResumeInterrupted";
import { ClosedNotice } from "./TaskClose";
import { HandoffNote } from "./HandoffNote";
import { QuestionBadge } from "./QuestionBadge";
import { StallBadge } from "./StallBadge";
import { SubagentPanel } from "./SubagentPanel";
import { SubagentScope, useSubagents, type SubagentRoute } from "./SubagentScope";
import { TranscriptLevelMenu } from "./TranscriptLevelMenu";
import { useBotRequests } from "./BotRequestCards";
import { KeptWorkNotice } from "./workflows/RemoteStep";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/**
 * Conversa de uma tarefa: transcript ao vivo e campo para continuar. `compact` (o painel do assistente) tira
 * a pasta e a autonomia da barra e aperta as margens. `compact="card"` (o cartão do Ao vivo) tira também o que o cabeçalho do
 * cartão já diz: o agent, o nome e o link; sem custo, espera ou "Cancelar tudo" para mostrar, a barra some. O rascunho é o
 * mesmo da tela da tarefa.
 */
export function ChatView({ task, compact = false, details, subagent, decorate, field = true }: {
  task: Task;
  compact?: boolean | "card";
  /** O que acompanha a mensagem, como a tela em que o usuário está. `told`: a última que o agent recebeu. Não vale para um comando nem para a resposta a uma pergunta. */
  decorate?: (text: string, told: string | null) => string;
  /** O subagente aberto na URL, na tela de chat. */
  subagent?: SubagentRoute;
  /** Na tela de chat: o painel de detalhes ao lado, com o botão que o abre e fecha no cabeçalho. */
  details?: { open: boolean; toggle: () => void; render: (messages: ReadonlyArray<UIMessage>, events: TaskEvent[]) => ReactNode };
  /** Sem o campo: a mesma conversa está aberta ao lado, e quem escreve é lá. */
  field?: boolean;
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
  const turnLine = useTurnLine(task, chat.messages, chat.partialMode);
  const running = !isIdle(task.status);
  const openFull = () => void navigate({ to: conversationRoute(task), params: { taskId: task.id }, search: (s) => s });
  const liveRunning = running || chat.optimisticRunning;
  const promote = usePromoteChat();
  const reading = useReadingPoint(task.id, eventsQuery.isSuccess);
  const { controller, scrollToEnd } = useScrollToEnd(reading.viewport);
  const spent = costText(taskParts(task), useCostDisplay());
  const archived = isSettled(task.status) && task.closed_at != null;
  const callInLine = useCallInLine(archived ? null : turnLine);
  // Um passo feito em outra máquina: esta tarefa só guarda os commits, e a conversa é a de lá.
  const kept = useKeptWork(task);
  const closed = archived || kept !== null || task.worktree != null && task.worktree.state !== "active";
  const apps = useMcpAppConversation(task, closed ? null : (text) =>
    update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") })));
  // Rostos de quem entregou resultado (as subtarefas, como os pedidos a bots).
  const tree = useTaskTree(task).data;
  // Os pedidos a bots desta conversa: no histórico, pelo horário; "Responder ao bot" vai ao campo.
  const bots = useBotRequests(task, closed, (text) => update((state) => ({ ...state, message: text })));
  // Parar fica no campo (Esc); com subtarefas ativas, o campo não oferece, e o botão daqui cancela tudo.
  const activeBelow = useActiveSubtasks(task);
  const cancelAll = running && activeBelow;

  const inCard = compact === "card";
  const bar = !inCard || !!spent || cancelAll || waitText(task, t) !== null;

  const view = (
    <div className={cx("av-chat-reading grid h-full min-h-0 min-w-0 flex-1", bar
      ? "grid-rows-[max-content_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]" : "grid-rows-[minmax(min(20%,4rem),1fr)_minmax(0,max-content)]")}>
      {bar && <ConversationHeader
        dense
        lead={!inCard && <span className="flex items-center gap-1.5"><TaskFace task={task} metadata showName size="sm" status={task.status} /><TaskCli task={task} /></span>}
        title={!compact && (
          <span className="text-fg flex min-w-0 items-center gap-0.5">
            <TaskMenu task={task}><span className="truncate font-medium" title={splitScreen(task.prompt).text}>{taskName(task)}</span></TaskMenu>
            <RenameTaskButton task={task} />
          </span>
        )}
        status={<>
          {!compact && <code className="min-w-0 truncate font-mono" title={agentDir(task)}>{basename(agentDir(task))}</code>}
          {!compact && <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>}
          {spent && <span className="tabular-nums">{spent}</span>}
          <WaitReason task={task} />
          {!compact && <StartNowButton task={task} />}
          {!compact && <StallBadge task={task} />}
          {!compact && <QuestionBadge task={task} />}
        </>}
        actions={<>
          {!compact && <PluginChat key={task.id} task={task.id}
            insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
            submit={closed ? undefined : chat.send} />}
          {!compact && <PluginChatHeader key={`hdr-${task.id}`} task={task.id}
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
                <MenuItem onSelect={openFull}>
                  {t("panel.openFull")}
                </MenuItem>
                {["task.aside", "task.fork"].map((id) => <ActionMenuItem key={id} id={id} target={{ kind: "task", task }} />)}
              </MenuContent>
            </Menu>
          ) : !inCard && (
            <>
              {task.chat ? <PromoteChatButton task={task} className={cx(ghost, "text-xs")} /> : <span>{t("panel.isTask")}</span>}
              <Button
                className={cx(ghost, "text-xs")}
                onClick={openFull}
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
      >
        {!compact && <PluginChatBanner task={task.id}
          insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
          submit={closed ? undefined : chat.send} />}
      </ConversationHeader>}
      <ScrollArea stickToEnd controller={controller} aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
        {/* Rola pelo teclado (é parada de tabulação); o clique não mostra o anel de foco (ver index.css). */}
        <ScrollAreaViewport
          ref={reading.ref}
          onScroll={(e) => reading.onScroll(e.currentTarget)}
          className="h-full overscroll-y-contain"
          {...pointerFocusProps}
        >
          <ScrollAreaContent className={cx("mx-auto flex max-w-4xl flex-col gap-4 py-3", compact ? "px-3" : "px-4")}>
            <HandoffNote task={task} />
            <MessageDraft cwd={task.cwd} update={closed ? undefined : update}>
              <RewindScope task={closed ? undefined : task} update={update}>
              <MessageActions key={task.id} task={compact ? undefined : task.id}>
                <TaskFileLinks task={task}>
                  <SelectionActions task={task} />
                  <CallInStatusLine value={callInLine}>
                  <LiveTranscript windowed openAt={reading.openAt} streaming={running} seq={chat.seq} key={task.id} messages={chat.messages} running={liveRunning} taskId={task.id} animateNew={eventsQuery.isSuccess} permissionDock roots={taskRoots(task)} runDir={runDir(task)}
                    face={<TaskFaceLine task={task} />} taskFace={(id) => subtaskFace(tree, id)} extras={bots.extras} />
                  </CallInStatusLine>
                </TaskFileLinks>
              </MessageActions>
              </RewindScope>
            </MessageDraft>
            {!compact && <><HeldDelivery task={task} /><Watches task={task} /><ResumeInterrupted task={task} /><FailureHint task={task} /></>}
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
      {archived ? <ClosedNotice reopen={task} /> : kept !== null ? kept && <KeptWorkNotice remote={kept} className="m-3" /> : !field ? <p className="text-muted-fg px-3 pt-2 pb-3 text-center text-xs">{t("live.chat.beside")}</p> : <Composer
        task={task}
        compact={!!compact}
        startup={chat.startup}
        line={turnLine}
        history={chat.history}
        lastRequest={chat.lastRequest}
        closed={closed}
        onSend={(...args) => {
          scrollToEnd();
          const [text, attachments, options, question, resend] = args;
          return chat.send(text, attachments, options, question, resend, decorate && ((own) => decorate(own, toldScreen([
            ...chat.messages.filter((m) => m.role === "user").map(messageText), ...(task.queue ?? []).map((item) => item.text),
          ]))));
        }}
        messages={chat.messages}
        continuing={bots.continuing}
        onContinuingChange={bots.setContinuing}
      />}
    </div>
  );
  return (
    <SubagentScope scope={subagents.scope} moved={subagents.moved}>
    <McpAppConversation value={apps}>
      {/* Sem o painel ao lado (a janela de baixo, a ajuda), a conversa do subagente cobre a do chat. */}
      <div className={cx("relative flex h-full min-h-0 min-w-0", details ? "av-chat-layout" : "flex-1")}>
        {view}
        {opened || (details?.open && details.render(chat.messages, events))}
      </div>
    </McpAppConversation>
    </SubagentScope>
  );
}
